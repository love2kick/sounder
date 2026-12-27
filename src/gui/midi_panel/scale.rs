//! The panel of the scale effect: the 12 keys of an octave and the key that each one goes to.

use eframe::egui::{Align2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use sounder_core::midi::NOTE_NAMES;
use sounder_engine::MidiNow;
use sounder_engine::midi_effects::scale::{KEYS, KeyMap, OUTSIDE, OWN, ROOT, SCALE, SHIFT};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{BUTTON_HEIGHT, Kind, Live, hover_in, label};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::lfo_panel::{self, step_menu};
use crate::gui::lfo_picture::{self, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::Keys;
use crate::gui::theme::{KEY_BLACK, KEY_WHITE, key_outside};

/// The keys of an octave from C that are black.
const BLACK: [usize; 5] = [1, 3, 6, 8, 10];

/// The first pitch of the keyboard: an octave in the middle, so each way stays in the range.
const FIRST: u8 = 60;

/// The panel of a scale effect.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    now: Option<&'a MidiNow>,
    map: KeyMap,
}

/// The areas of the picture: the keys, and the keys that they go to.
#[derive(Clone, Copy)]
struct Rooms {
    keys: Rect,
    targets: Rect,
}

impl Rooms {
    fn new(rect: Rect) -> Self {
        let inner = Rect::from_min_max(
            rect.min + vec2(3.0, GRIP.y + 3.0),
            rect.max - vec2(3.0, 3.0),
        );
        let row = (inner.height() * 0.36).round();
        Self {
            keys: Rect::from_min_size(inner.min, vec2(inner.width(), row)),
            targets: Rect::from_min_max(pos2(inner.left(), inner.bottom() - row), inner.max),
        }
    }

    /// Give the column of a key in a row.
    fn key(row: Rect, key: usize) -> Rect {
        let width = row.width() / 12.0;
        let min = pos2(row.left() + key as f32 * width, row.top());
        Rect::from_min_size(min, vec2(width, row.height()))
    }

    fn key_at(self, x: f32) -> usize {
        let place = (x - self.keys.left()) / self.keys.width() * 12.0;
        (place.max(0.0) as usize).min(11)
    }
}

/// Give the name of a pitch with its octave.
fn name(pitch: u8) -> String {
    let octave = i32::from(pitch) / 12 - 1;
    format!("{}{octave}", NOTE_NAMES[usize::from(pitch % 12)])
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        Self {
            parts,
            now: live.now,
            map: KeyMap::of(&parts.values),
        }
    }

    fn root(&self) -> usize {
        self.parts.values[ROOT] as usize
    }

    /// Give the changes that store the keys of now as own keys.
    fn own_keys(&self) -> Vec<(usize, f32)> {
        let is_on = |n: usize| self.map.mask() & 1 << n != 0;
        let mut changes: Vec<_> = (0..12)
            .map(|n| (OWN + n, f32::from(u8::from(is_on(n)))))
            .collect();
        changes.push((KEYS, 1.0));
        changes
    }

    /// Give the action of a click on a key: it goes into the scale or out of it. A scale of the
    /// list becomes an own one.
    fn toggle(&self, key: usize) -> Action {
        let mut changes = self.own_keys();
        let degree = (key + 12 - self.root()) % 12;
        changes[degree].1 = 1.0 - changes[degree].1;
        Action::Device(DeviceAction::Edit(
            self.parts.id,
            "Change scale key",
            changes,
        ))
    }

    /// Tell if a key of the picture sounds in any octave: going in, and coming out.
    fn sounds(&self, key: usize) -> [bool; 2] {
        let held = self.now.map_or([0; 2], |now| now.held);
        held.map(|held| {
            (0..11).any(|octave| {
                held.checked_shr(key as u32 + 12 * octave)
                    .is_some_and(|held| held & 1 != 0)
            })
        })
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let own = "Edit as own keys";
        let action = (self.parts.values[KEYS] < 0.5)
            .then(|| Action::Device(DeviceAction::Edit(self.parts.id, own, self.own_keys())));
        menu_item(ui, own, action, actions);
        let all = |on: f32| {
            (0..12)
                .map(|n| (OWN + n, on))
                .chain([(KEYS, 1.0)])
                .collect()
        };
        for (name, on) in [("All keys on", 1.0), ("All keys off", 0.0)] {
            menu_item(
                ui,
                name,
                lfo_panel::edit(self.parts, name, all(on)),
                actions,
            );
        }
        ui.separator();
        let name = "Reset scale";
        let whole: Vec<usize> = (0..self.parts.infos.len()).collect();
        menu_item(ui, name, self.parts.reset(name, &whole), actions);
    }

    fn paint(&self, ui: &Ui, rect: Rect, rooms: Rooms, hot: Option<usize>) {
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let accent = visuals.selection.stroke.color;
        let targets: Vec<Option<u8>> = (0..12).map(|key| self.map.target(FIRST + key)).collect();
        let columns = painter.with_clip_rect(rooms.keys.union(rooms.targets));
        for key in 0..12 {
            let is_in = self.map.contains(i32::from(FIRST) + key as i32);
            let is_target = targets
                .iter()
                .flatten()
                .any(|to| usize::from(to % 12) == key);
            let sounds = self.sounds(key);
            for (row, is_lit, sounds) in [
                (rooms.keys, is_in, sounds[0]),
                (rooms.targets, is_target, sounds[1]),
            ] {
                let cell = Rooms::key(row, key).shrink2(vec2(1.0, 0.0));
                let is_black = BLACK.contains(&key);
                let color = if is_black { KEY_BLACK } else { KEY_WHITE };
                let color = if is_lit { color } else { key_outside(color) };
                painter.rect_filled(cell, 2.0, color);
                if is_lit {
                    let foot = Rect::from_min_max(pos2(cell.left(), cell.bottom() - 4.0), cell.max);
                    painter.rect_filled(foot, 0.0, accent);
                }
                if sounds {
                    painter.rect_filled(cell, 2.0, accent.gamma_multiply(0.7));
                }
                if row == rooms.keys && hot == Some(key) {
                    let edge = Stroke::new(2.0, accent);
                    painter.rect_stroke(cell, 2.0, edge, StrokeKind::Inside);
                }
            }
            let from = Rooms::key(rooms.keys, key).center_bottom() + vec2(0.0, 2.0);
            let Some(to) = targets[key] else {
                // The note is mute: a cross.
                let at = from + vec2(0.0, 6.0);
                let edge = Stroke::new(1.5, dim_color(visuals));
                for side in [-1.0, 1.0] {
                    let arm = vec2(3.0 * side, 3.0);
                    painter.line_segment([at - arm, at + arm], edge);
                }
                continue;
            };
            let steps = f32::from(to) - f32::from(FIRST) - key as f32;
            let width = rooms.keys.width() / 12.0;
            let is_moved = steps != 0.0;
            let part = if is_moved { 1.0 } else { 0.5 };
            let way = Stroke::new(1.5, accent.gamma_multiply(part));
            // A way over an edge of the octave comes in again at the other edge.
            for octave in [-24.0, -12.0, 0.0, 12.0, 24.0] {
                let start = from + vec2(octave * width, 0.0);
                let end = pos2(start.x + steps * width, rooms.targets.top() - 2.0);
                columns.add(Shape::line_segment([start, end], way));
            }
        }
        for (key, note) in NOTE_NAMES.iter().enumerate() {
            let is_black = BLACK.contains(&key);
            let cell = Rooms::key(rooms.keys, key);
            let ink = if is_black { KEY_WHITE } else { KEY_BLACK };
            let font = crate::gui::small_mono(ui.style());
            painter.text(cell.center(), Align2::CENTER_CENTER, note, font, ink);
        }
        if self.map.mask() == 0 {
            let at = rooms.targets.center();
            label(
                ui,
                &painter,
                (at.x, at.y),
                Align2::CENTER_CENTER,
                "No key: all notes stay",
            );
        }
    }

    /// Give the text of a key for the hint.
    fn describe(&self, key: usize) -> String {
        let pitch = FIRST + key as u8;
        match self.map.target(pitch) {
            None => format!("{} is mute\n", name(pitch)),
            Some(to) if to == pitch => format!("{} stays\n", name(pitch)),
            Some(to) => format!("{} goes to {}\n", name(pitch), name(to)),
        }
    }
}

impl Kind for Panel<'_> {
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let is_own = self.parts.values[KEYS] >= 0.5;
        for (to, name, hint) in [
            (0.0, "Scale", "Take the keys of a scale from the list"),
            (
                1.0,
                "Own",
                "Take your own keys: click on the keys of the picture",
            ),
        ] {
            let look = (vec2(42.0, BUTTON_HEIGHT), name, hint);
            let state = (KEYS, to, is_own == (to == 1.0));
            self.parts.switch(ui, knobs, look, state, actions);
        }
        ui.add_space(4.0);
        let hint = "Scale: the keys that the notes go to";
        ui.add_enabled_ui(!is_own, |ui| step_menu(ui, knobs, SCALE, hint, actions));
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Scale picture");
        let rooms = Rooms::new(rect);
        let hot = hover_in(&response, rooms.keys).map(|at| rooms.key_at(at.x));
        if let Some(key) = hot.filter(|_| response.clicked()) {
            actions.push(self.toggle(key));
        }
        response.context_menu(|ui| self.menu(ui, actions));
        self.parts.turn(ui, &response, SHIFT, actions);
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, rooms, hot);
        }
        response.hint_with(|| {
            let key = hot.map_or_else(String::new, |key| self.describe(key));
            format!(
                "{key}Top: the keys that you play. Bottom: the keys that sound. A line shows \
                 where a note goes, a cross is a note that is mute. Click a key to put it into the \
                 scale or to take it out: the scale becomes your own. Wheel: Shift.\nRight-click \
                 for the menu."
            )
        });
        let root = |x: f32| rooms.key_at(x) as f32;
        let place = Rooms::key(rooms.keys, self.root()).center().x;
        let list = [LfoHandle {
            name: "Root handle",
            text: "R",
            index: ROOT,
            at: pos2(place, rect.top() + 1.0 + GRIP.y / 2.0),
            is_off: false,
            help: "the first key of the scale. The other keys move with it",
            drag: Drag::Along(&root),
        }];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let list = [(ROOT, "Root"), (OUTSIDE, "Outside"), (SHIFT, "Shift")];
        self.parts.knobs(ui, knobs, &list, knob_hint, actions);
    }

    /// Left and Right move the root, Up and Down the shift, Page Up and Page Down select a scale.
    fn keys(&self, _: &Ui, keys: &Keys, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let [along, up, page] = keys.steps;
        for (index, by) in [(ROOT, along), (SHIFT, up), (SCALE, -page)] {
            if by != 0.0 {
                actions.push(parts.set(index, parts.values[index] + by));
            }
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Root" => "Root: the first key of the scale",
        "Outside" => {
            "Outside: a note that is not in the scale goes to the nearest key, up, down, or is mute"
        }
        _ => "Shift: moves all notes by this many keys of the scale up or down",
    }
}
