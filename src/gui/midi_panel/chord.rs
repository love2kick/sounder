//! The panel of the chord effect: the added voices over a small keyboard. The place of a voice is
//! its interval, the height is its velocity.

use eframe::egui::{Align2, CursorIcon, Id, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use sounder_engine::MidiNow;
use sounder_engine::midi_effects::chord::{
    CHORDS, DIRECTION, STRUM, VOICES, chord_name, shift_param, velocity_param,
};
use sounder_ui::handle::GRIP;

use super::{Kind, Live, button, label};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::lfo_panel;
use crate::gui::lfo_picture::{self, Axes};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::{Keys, Spot};
use crate::gui::theme::{KEY_BLACK, KEY_WHITE};

/// The largest interval in semitones.
const MOST: i32 = 24;

/// The number of keys of the small keyboard.
const KEYS: f32 = (2 * MOST + 1) as f32;

/// The height of the small keyboard in points.
const KEYBOARD: f32 = 16.0;

/// The width of the place for the voices that are off in points.
const OFF: f32 = 22.0;

/// The keys of an octave from C that are black.
const BLACK: [i32; 5] = [1, 3, 6, 8, 10];

/// The names of the handles for the accessibility tools and in the boxes.
const VOICE_NAMES: [(&str, &str); VOICES] = [
    ("Voice 1 handle", "1"),
    ("Voice 2 handle", "2"),
    ("Voice 3 handle", "3"),
    ("Voice 4 handle", "4"),
    ("Voice 5 handle", "5"),
];

/// The panel of a chord effect.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    now: Option<&'a MidiNow>,
    /// The voice whose knobs the panel shows.
    voice: usize,
}

impl<'a> Panel<'a> {
    pub(super) fn new(ui: &Ui, parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        let voice = ui.data(|d| d.get_temp(voice_id(parts))).unwrap_or(0);
        Self {
            parts,
            now: live.now,
            voice,
        }
    }

    fn select(&self, ui: &Ui, voice: usize) {
        ui.data_mut(|d| d.insert_temp(voice_id(self.parts), voice));
    }

    fn shift(&self, voice: usize) -> i32 {
        self.parts.values[shift_param(voice)].round() as i32
    }

    /// Give the action that sets the voices to a chord with a name.
    fn set_chord(&self, shifts: &[i8]) -> Option<Action> {
        let changes = (0..VOICES).map(|n| {
            let shift = shifts.get(n).copied().unwrap_or(0);
            (shift_param(n), f32::from(shift))
        });
        lfo_panel::edit(self.parts, "Set chord", changes.collect())
    }

    /// Give the action that adds `by` semitones to all voices that are on, or `None` if a voice
    /// leaves the range or comes to the played note.
    fn invert(&self, up: bool) -> Option<Action> {
        let on = (0..VOICES).filter(|n| self.shift(*n) != 0);
        // The lowest voice goes up an octave, or the highest one down.
        let voice = if up {
            on.min_by_key(|n| self.shift(*n))?
        } else {
            on.max_by_key(|n| self.shift(*n))?
        };
        let to = self.shift(voice) + if up { 12 } else { -12 };
        (to != 0 && to.abs() <= MOST).then(|| {
            let change = (shift_param(voice), to as f32);
            Action::Device(DeviceAction::Edit(
                self.parts.id,
                "Move voice by an octave",
                vec![change],
            ))
        })
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let parts = self.parts;
        menu_item(ui, "Lowest voice up an octave", self.invert(true), actions);
        let name = "Highest voice down an octave";
        menu_item(ui, name, self.invert(false), actions);
        ui.separator();
        let name = "Reset velocities";
        let velocities: Vec<usize> = (0..VOICES).map(velocity_param).collect();
        menu_item(ui, name, parts.reset(name, &velocities), actions);
        let name = "Reset chord";
        let shifts: Vec<usize> = (0..VOICES).map(shift_param).collect();
        menu_item(ui, name, parts.reset(name, &shifts), actions);
    }

    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes, keyboard: Rect) {
        let lines = [(1.0, ""), (2.0, ""), (0.0, "")];
        lfo_picture::paint_grid(ui, rect, axes, &lines);
        let painter = ui.painter_at(rect);
        let accent = ui.visuals().selection.stroke.color;
        let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let width = keyboard.width() / KEYS;
        let is_held = self.now.is_some_and(|now| now.held[0] != 0);
        let shifts = (0..VOICES).map(|n| self.shift(n));
        let voices: Vec<i32> = shifts.filter(|shift| *shift != 0).collect();
        for shift in -MOST..=MOST {
            let left = keyboard.left() + (shift + MOST) as f32 * width;
            let key = Rect::from_x_y_ranges(left..=left + width, keyboard.y_range());
            let is_black = BLACK.contains(&shift.rem_euclid(12));
            let color = if is_black { KEY_BLACK } else { KEY_WHITE };
            painter.rect_filled(key.shrink2(vec2(0.25, 0.0)), 0.0, color);
            if shift == 0 || voices.contains(&shift) {
                let part = if is_held || shift == 0 { 1.0 } else { 0.75 };
                painter.rect_filled(key, 0.0, accent.gamma_multiply(part));
            }
            if shift.rem_euclid(12) == 0 {
                let x = key.center().x;
                painter.vline(x, axes.rect.y_range(), Stroke::new(1.0, line));
                let at = (x, rect.top() + 1.0);
                label(ui, &painter, at, Align2::CENTER_TOP, &format!("{shift:+}"));
            }
        }
        for voice in 0..VOICES {
            let shift = self.shift(voice);
            let velocity = self.parts.values[velocity_param(voice)];
            if shift != 0 {
                let x = self.x(axes, shift);
                let part = if is_held { 1.0 } else { 0.6 };
                let stem = Stroke::new(width.max(2.0), accent.gamma_multiply(part));
                painter.vline(x, axes.y(velocity)..=axes.rect.bottom(), stem);
            }
        }
        // The played note has its own velocity.
        let x = self.x(axes, 0);
        let stem = Stroke::new(width.max(2.0), accent);
        painter.vline(x, axes.y(1.0)..=axes.rect.bottom(), stem);
        let at = (rect.left() + 3.0, rect.bottom() - 2.0);
        label(ui, &painter, at, Align2::LEFT_BOTTOM, "Off");
    }

    /// Give the place of an interval in semitones.
    fn x(&self, axes: Axes, shift: i32) -> f32 {
        axes.x(((shift + MOST) as f32 + 0.5) / KEYS)
    }

    /// Give the interval at a place. Left of the keyboard the voice is off. A voice cannot stand
    /// on the played note: that is the value "off".
    fn shift_at(&self, axes: Axes, x: f32) -> f32 {
        let place = axes.part(x) * KEYS;
        if place < 0.0 {
            return 0.0;
        }
        let shift = (place as i32 - MOST).min(MOST);
        if shift != 0 {
            return shift as f32;
        }
        if place.fract() < 0.5 { -1.0 } else { 1.0 }
    }

    /// Give the place of the handle of a voice. The voices that are off wait on the left.
    fn place(&self, rect: Rect, axes: Axes, voice: usize) -> Pos2 {
        let shift = self.shift(voice);
        if shift == 0 {
            let step = (axes.rect.height() - GRIP.y) / (VOICES - 1) as f32;
            let y = axes.rect.top() + GRIP.y / 2.0 + step * voice as f32;
            return pos2(rect.left() + OFF / 2.0, y);
        }
        let velocity = self.parts.values[velocity_param(voice)];
        pos2(self.x(axes, shift), axes.y(velocity))
    }

    fn handle(&self, ui: &Ui, (rect, axes): (Rect, Axes), voice: usize, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let (name, text) = VOICE_NAMES[voice];
        let [shift, velocity] = [shift_param(voice), velocity_param(voice)];
        let at = self.place(rect, axes, voice);
        let spot = Spot {
            name,
            text,
            at,
            index: shift,
            is_off: self.shift(voice) == 0,
            cursor: CursorIcon::Move,
        };
        let resets = [shift, velocity];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle_of(ui, rect, &spot, (at, &resets), actions, menu);
        if shown.response.is_pointer_button_down_on() {
            self.select(ui, voice);
        }
        if let Some(place) = shown.place {
            let mut changes = vec![(shift, self.shift_at(axes, place.x))];
            // A voice that is off has no height.
            if self.shift(voice) != 0 && (place.y - at.y).abs() > 0.01 {
                changes.push((velocity, axes.value(place.y).clamp(0.0, 2.0)));
            }
            actions.push(DeviceAction::Params(parts.id, changes).into());
        }
        let help = format!(
            "left and right for the interval, up and down for the velocity (now {}). At the left \
             edge the voice is off",
            parts.text(velocity)
        );
        parts.explain(ui, rect, shown, &spot, &help);
    }
}

fn voice_id(parts: &Parts<'_>) -> Id {
    parts.part_id("voice")
}

impl Kind for Panel<'_> {
    fn buttons(&self, ui: &mut Ui, _: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let name = chord_name(&self.parts.values).unwrap_or("Own chord");
        let menu = eframe::egui::Button::new(name).min_size(vec2(96.0, super::BUTTON_HEIGHT));
        let (response, _) =
            eframe::egui::containers::menu::MenuButton::from_button(menu).ui(ui, |ui: &mut Ui| {
                for (name, shifts) in CHORDS {
                    menu_item(ui, name, self.set_chord(shifts), actions);
                }
            });
        response.hint("Chord: set the intervals of the voices from a list of chords");
        ui.add_space(4.0);
        ui.small("Voice");
        for (voice, (_, name)) in VOICE_NAMES.iter().enumerate() {
            let hint = "Show the knobs of this voice";
            if button(ui, (name, 20.0), voice == self.voice, hint) {
                self.select(ui, voice);
            }
        }
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Chord picture");
        let inner = Rect::from_min_max(rect.min + vec2(OFF, 14.0), rect.max - vec2(3.0, 3.0));
        let keyboard = Rect::from_min_max(pos2(inner.left(), inner.bottom() - KEYBOARD), inner.max);
        let stems = Rect::from_min_max(inner.min, pos2(inner.right(), keyboard.top() - 1.0));
        let axes = Axes::new(stems, 2.0, 0.0).within(rect);
        response.context_menu(|ui| self.menu(ui, actions));
        (self.parts).turn(ui, &response, velocity_param(self.voice), actions);
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes, keyboard);
        }
        response.hint(
            "The voices that the effect adds to each note. The place over the keyboard is the \
             interval in semitones, the height is the velocity: the line in the middle is the \
             velocity of the played note. Wheel: the velocity of the selected voice.\nRight-click \
             for the menu.",
        );
        // The selected voice is on top.
        let others = (0..VOICES).filter(|voice| *voice != self.voice);
        for voice in others.chain([self.voice]) {
            self.handle(ui, (rect, axes), voice, actions);
        }
    }

    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let voice = [
            (shift_param(self.voice), "Shift"),
            (velocity_param(self.voice), "Velocity"),
        ];
        self.parts.knobs(ui, knobs, &voice, knob_hint, actions);
        self.parts.mark(ui);
        let list = [(STRUM, "Strum"), (DIRECTION, "Strum from")];
        self.parts.knobs(ui, knobs, &list, knob_hint, actions);
    }

    /// Left and Right move the selected voice by a semitone, Up and Down change its velocity,
    /// Page Up and Page Down select a voice.
    fn keys(&self, ui: &Ui, keys: &Keys, actions: &mut Vec<Action>) {
        let [along, up, page] = keys.steps;
        let parts = self.parts;
        let [shift, velocity] = [shift_param(self.voice), velocity_param(self.voice)];
        if along != 0.0 {
            actions.push(parts.set(shift, parts.values[shift] + along));
        }
        if up != 0.0 {
            let by = if keys.fine { 0.01 } else { 0.05 };
            actions.push(parts.set(velocity, parts.values[velocity] + up * by));
        }
        if page != 0.0 {
            let voice = self.voice as i32 + page as i32;
            self.select(ui, voice.rem_euclid(VOICES as i32) as usize);
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Shift" => "Shift: the interval of the selected voice in semitones. 0 is off",
        "Velocity" => "Velocity: the velocity of the selected voice as a part of the played one",
        "Strum" => "Strum: the time between the starts of two voices. 0 starts all at once",
        _ => "Strum from: the voice that starts first, the lowest or the highest one",
    }
}
