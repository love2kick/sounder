//! The first row: the note value and the switches, and the menu of the pictures.

use eframe::egui::{self, Button, ComboBox, Ui, vec2};
use sounder_dsp::effects::echo;

use super::hints::control_hint;
use super::note::Note;
use super::{Panel, PanelKnobs, ROW};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::large_view;

/// The width of the menu of the note values in points.
const NOTE_WIDTH: f32 = 92.0;

impl Panel<'_> {
    /// Show the note value, the character, the switches and Large.
    pub(super) fn switches(
        &self,
        ui: &mut Ui,
        width: f32,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            let spacing = ui.spacing_mut();
            spacing.item_spacing.x = 3.0;
            spacing.interact_size.y = ROW;
            spacing.button_padding.x = 3.0;
            self.note_menu(ui, knobs, actions);
            let is_on = |index| self.is_on(index);
            let digital = is_on(echo::CHARACTER);
            let to_digital = |value: f32| self.edit("Character", vec![(echo::CHARACTER, value)]);
            let buttons = [
                ("3", 20.0, echo::TRIPLET, is_on(echo::TRIPLET)),
                ("Tape", 40.0, echo::CHARACTER, !digital),
                ("Digital", 48.0, echo::CHARACTER, digital),
                ("Ping-pong", 68.0, echo::PING_PONG, is_on(echo::PING_PONG)),
                ("Reverse", 56.0, echo::REVERSE, is_on(echo::REVERSE)),
                ("Freeze", 52.0, echo::FREEZE, is_on(echo::FREEZE)),
            ];
            for (name, width, index, is_selected) in buttons {
                let reason = self.reason(index);
                let response = ui.add_enabled_ui(reason.is_none(), |ui| {
                    let button = Button::new(name).selected(is_selected);
                    ui.add_sized(vec2(width, ROW), button)
                });
                let response = response.inner.hint(control_hint(index));
                let response = response.why(reason.unwrap_or_default());
                if knobs.attach(ui, &response, index, actions) && response.clicked() {
                    actions.extend(match name {
                        "Tape" => to_digital(0.0),
                        "Digital" => to_digital(1.0),
                        "3" => self.toggle("Triplet", index),
                        _ => self.toggle(self.infos[index].name, index),
                    });
                }
            }
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    large_view::button(ui, self.id);
                });
            }
        });
    }

    /// Show the menu of the note values. It sets Sync and Triplet together.
    fn note_menu(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let reason = self.reason(echo::SYNC);
        let text = self
            .note()
            .map_or_else(|| "Sync off".to_owned(), Note::name);
        let shown = ui.add_enabled_ui(reason.is_none(), |ui| {
            // The box adds its icon and its margins to the width of the text.
            ui.set_width(NOTE_WIDTH);
            ComboBox::from_id_salt(self.part_id("note"))
                .width(NOTE_WIDTH)
                .height(320.0)
                .truncate()
                .selected_text(text.as_str())
                .show_ui(ui, |ui| self.notes(ui, "Off", actions))
                .response
        });
        let response = shown.inner;
        response.widget_info(|| {
            let mut info =
                egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Delay note value");
            info.current_text_value = Some(text.clone());
            info
        });
        let response = response.hint(control_hint(echo::SYNC));
        let response = response.why(reason.unwrap_or_default());
        knobs.attach(ui, &response, echo::SYNC, actions);
    }

    /// Show the items of the note values with `off` for the free time.
    pub(super) fn notes(&self, ui: &mut Ui, off: &str, actions: &mut Vec<Action>) {
        let now = self.note();
        let items = std::iter::once(None).chain(Note::all().into_iter().map(Some));
        for note in items {
            let name = note.map_or_else(|| off.to_owned(), Note::name);
            if ui.selectable_label(note == now, name).clicked() {
                actions.extend(self.set_note(note));
                ui.close();
            }
        }
    }

    /// Show the menu of the pictures: the note values, the character and the switches.
    pub(super) fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let is_free = !self.is_on(echo::FREEZE);
        ui.add_enabled_ui(is_free, |ui| {
            self.notes(ui, "Sync off", actions);
            ui.separator();
            for (name, value) in [("Tape", 0.0), ("Digital", 1.0)] {
                let is_now = self.values[echo::CHARACTER] == value;
                if ui.radio(is_now, name).clicked() {
                    actions.extend(self.edit("Character", vec![(echo::CHARACTER, value)]));
                    ui.close();
                }
            }
        });
        ui.separator();
        for index in [echo::PING_PONG, echo::REVERSE, echo::FREEZE] {
            let name = self.infos[index].name;
            let mut on = self.is_on(index);
            let is_enabled = self.reason(index).is_none();
            let item = ui.add_enabled(is_enabled, egui::Checkbox::new(&mut on, name));
            if item.clicked() {
                actions.extend(self.toggle(name, index));
                ui.close();
            }
        }
        ui.separator();
        let is_apart = is_free && self.values[echo::RIGHT_TIME] != 1.0;
        let link = Button::new("Link the right time");
        if ui.add_enabled(is_apart, link).clicked() {
            actions.extend(self.reset(echo::RIGHT_TIME));
            ui.close();
        }
    }
}
