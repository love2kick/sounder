//! The first row: the types, Freeze and Large, and the menu of the pictures.

use eframe::egui::{self, Button, Ui};
use sounder_dsp::effects::reverb::{self, Kind};

use super::{ONLY_CLASSIC, Panel, TYPE_BUTTON};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::panel_parts::PanelKnobs;
use crate::gui::panel_window;

impl Panel<'_> {
    /// Show the buttons of the types, Freeze and Large.
    pub(super) fn types(
        &self,
        ui: &mut Ui,
        width: f32,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = TYPE_BUTTON.y;
            for kind in Kind::ALL {
                let button = Button::selectable(kind == self.kind, kind.name());
                let response = ui.add_sized(TYPE_BUTTON, button).hint(kind_hint(kind));
                if knobs.attach(ui, &response, reverb::TYPE, actions) && response.clicked() {
                    actions.extend(self.set_kind(kind));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.parts.large {
                    panel_window::button(ui, self.parts.id);
                }
                let button = Button::new("Freeze").selected(self.is_frozen());
                let response = ui.add_enabled_ui(!self.is_classic(), |ui| {
                    ui.add_sized(TYPE_BUTTON, button)
                        .hint(
                            "Hold the tail without an end (Enter). New sound gives only early \
                             reflections. An export ends after its tail time",
                        )
                        .on_disabled_hover_text(ONLY_CLASSIC)
                });
                let response = response.inner;
                if knobs.attach(ui, &response, reverb::FREEZE, actions) && response.clicked() {
                    actions.extend(self.toggle_freeze());
                }
            });
        });
    }

    /// Show the menu of the pictures: the types, Freeze and the balance.
    pub(super) fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for kind in Kind::ALL {
            if ui.radio(kind == self.kind, kind.name()).clicked() {
                actions.extend(self.set_kind(kind));
                ui.close();
            }
        }
        if self.is_classic() {
            return;
        }
        ui.separator();
        let mut frozen = self.is_frozen();
        if ui.checkbox(&mut frozen, "Freeze").clicked() {
            actions.extend(self.toggle_freeze());
            ui.close();
        }
        ui.separator();
        for (name, value) in [
            ("Early only", -1.0),
            ("Tail only", 1.0),
            ("Early and tail", 0.0),
        ] {
            let is_now = self.parts.values[reverb::BALANCE] == value;
            if ui.radio(is_now, name).clicked() {
                actions.extend(self.edit("Reverb balance", reverb::BALANCE, value));
                ui.close();
            }
        }
    }
}

/// Tell what a type is for.
fn kind_hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Classic => "Classic: the reverb of older projects. Size sets its decay time",
        Kind::Room => "Room: a small space with early walls, for drums and dry sounds",
        Kind::Hall => "Hall: a large space with a smooth, long tail",
        Kind::Plate => "Plate: a dense tail from the first moment, for vocals and snares",
        Kind::Ambience => "Ambience: a short space around a dry sound",
    }
}
