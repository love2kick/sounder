//! The panel of the note length: what comes out for a short key and for a long one.

use eframe::egui::{Align2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use sounder_engine::midi_effects::length::{
    GATE, KEY_UP, LENGTH, TIME, UNIT, ends_with_key, is_time,
};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{BUTTON_HEIGHT, Kind, label};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::Keys;

/// The ends of the two keys of the example as parts of the picture.
const EXAMPLE: [f32; 2] = [0.2, 0.92];

/// The room of the names at the left edge in points.
const NAMES: f32 = 28.0;

/// The times with a line and a text in seconds.
const TIMES: [(f32, &str); 5] = [
    (0.01, "10 ms"),
    (0.05, "50"),
    (0.2, "200 ms"),
    (1.0, "1 s"),
    (4.0, "4"),
];

/// The panel of a note length.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>) -> Self {
        Self { parts }
    }

    /// Give the parameter of the length that the handle moves.
    fn index(&self) -> usize {
        if is_time(&self.parts.values) {
            TIME
        } else {
            GATE
        }
    }

    /// Give the part of the picture of a value: the time is on a logarithmic axis, the gate from
    /// 0 to its most is on a line.
    fn part(&self, index: usize, value: f32) -> f32 {
        let info = &self.parts.infos[index];
        if index == TIME {
            info.to_normalized(value)
        } else {
            value / info.max
        }
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let name = "Reset length";
        let all = [LENGTH, GATE, UNIT, TIME, KEY_UP];
        menu_item(ui, name, self.parts.reset(name, &all), actions);
    }

    fn paint(&self, ui: &Ui, rect: Rect, room: Rect) {
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let x = |part: f32| room.left() + room.width() * part;
        let mut grid: Vec<(f32, String)> = Vec::new();
        if self.index() == TIME {
            let times = TIMES.iter();
            grid.extend(times.map(|(time, text)| (self.part(TIME, *time), (*text).to_owned())));
        } else {
            let gates = [0.5, 1.0, 1.5].into_iter();
            grid.extend(gates.map(|gate: f32| {
                let text = if gate == 1.0 {
                    self.parts.text(LENGTH)
                } else {
                    format!("{:.0} %", gate * 100.0)
                };
                (self.part(GATE, gate), text)
            }));
        }
        for (part, text) in grid {
            painter.vline(x(part), room.y_range(), Stroke::new(1.0, line));
            let at = (x(part), rect.top() + 1.0);
            label(ui, &painter, at, Align2::CENTER_TOP, &text);
        }
        let values = &self.parts.values;
        let length = self.part(self.index(), values[self.index()]);
        let row = room.height() / 4.0;
        let accent = visuals.selection.stroke.color;
        for (n, key) in EXAMPLE.into_iter().enumerate() {
            let end = if ends_with_key(values) {
                length.min(key)
            } else {
                length
            };
            for (m, (name, part)) in [("Key", key), ("Out", end)].into_iter().enumerate() {
                let top = room.top() + row * (2 * n + m) as f32;
                let bar = Rect::from_min_max(
                    pos2(room.left(), top + 2.0),
                    pos2(x(part), top + row - 2.0),
                );
                if m == 0 {
                    let edge = Stroke::new(1.0, dim_color(visuals));
                    painter.rect_stroke(bar, 1.0, edge, StrokeKind::Inside);
                } else {
                    painter.rect_filled(bar, 1.0, accent.gamma_multiply(0.7));
                }
                let at = (rect.left() + 3.0, bar.center().y);
                label(ui, &painter, at, Align2::LEFT_CENTER, name);
            }
        }
    }
}

impl Kind for Panel<'_> {
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let values = &self.parts.values;
        for (index, to, name, width, hint) in [
            (
                UNIT,
                0.0,
                "Note",
                40.0,
                "The length is a note value: it follows the tempo",
            ),
            (
                UNIT,
                1.0,
                "Time",
                40.0,
                "The length is a time: it does not follow the tempo",
            ),
        ] {
            let look = (vec2(width, BUTTON_HEIGHT), name, hint);
            let state = (index, to, values[index] == to);
            self.parts.switch(ui, knobs, look, state, actions);
        }
        ui.add_space(4.0);
        let is_on = ends_with_key(values);
        let hint = "The note ends with its key, if the key comes up before the end of the length";
        let look = (vec2(82.0, BUTTON_HEIGHT), "End with key", hint);
        let to = f32::from(u8::from(!is_on));
        (self.parts).switch(ui, knobs, look, (KEY_UP, to, is_on), actions);
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Length picture");
        let room = Rect::from_min_max(
            rect.min + vec2(NAMES, 13.0),
            rect.max - vec2(8.0, GRIP.y + 3.0),
        );
        let index = self.index();
        response.context_menu(|ui| self.menu(ui, actions));
        self.parts.turn(ui, &response, index, actions);
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, room);
        }
        response.hint(
            "What the effect gives for a short key and for a long key. The frame is the key, the \
             bar under it is the note that comes out. Wheel: the length.\nRight-click for the menu.",
        );
        let info = &self.parts.infos[index];
        let value = |x: f32| {
            let part = ((x - room.left()) / room.width()).clamp(0.0, 1.0);
            if index == TIME {
                info.from_normalized(part)
            } else {
                part * info.max
            }
        };
        let place = self.part(index, self.parts.values[index]);
        let list = [LfoHandle {
            name: "Length handle",
            text: if index == TIME { "T" } else { "G" },
            index,
            at: pos2(
                room.left() + room.width() * place,
                rect.bottom() - 1.0 - GRIP.y / 2.0,
            ),
            is_off: false,
            help: if index == TIME {
                "the length of all notes"
            } else {
                "the part of the note value that a note plays"
            },
            drag: Drag::Along(&value),
        }];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let list = [(LENGTH, "Length"), (GATE, "Gate"), (TIME, "Time")];
        self.parts.knobs(ui, knobs, &list, knob_hint, actions);
    }

    /// Left and Right change the length by 5 %, Page Up and Page Down select a note value.
    fn keys(&self, _: &Ui, keys: &Keys, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let [along, _, page] = keys.steps;
        if along != 0.0 {
            let index = self.index();
            let info = &parts.infos[index];
            let by = if keys.fine { 0.005 } else { 0.05 };
            let part = info.to_normalized(parts.values[index]) + along * by;
            actions.push(parts.set(index, info.from_normalized(part.clamp(0.0, 1.0))));
        }
        if page != 0.0 {
            actions.push(parts.set(LENGTH, parts.values[LENGTH] + page));
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Length" => "Length: the note value of all notes",
        "Gate" => "Gate: the part of the note value that a note plays. 200 % is twice the value",
        _ => "Time: the length of all notes in milliseconds or seconds",
    }
}
