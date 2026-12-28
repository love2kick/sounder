//! The menu of a band.

use eframe::egui::Ui;
use sounder_dsp::effects::distortion::{Kind, STATE_MUTE, STATE_ON};

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};

impl Panel<'_> {
    /// Show the menu of a band: the types, the state, split at `hz`, and remove.
    pub(super) fn band_menu(&self, ui: &mut Ui, n: usize, hz: f32, actions: &mut Vec<Action>) {
        for kind in Kind::ALL {
            if ui.radio(kind == self.kind(n), kind.name()).clicked() {
                if kind != self.kind(n) {
                    actions.push(self.set_kind(n, kind));
                }
                ui.close();
            }
        }
        ui.separator();
        let mut on = self.state(n) == STATE_ON;
        if ui.checkbox(&mut on, "On").clicked() {
            actions.push(self.toggle_on(n));
            ui.close();
        }
        let mut mute = self.state(n) == STATE_MUTE;
        if ui.checkbox(&mut mute, "Mute").clicked() {
            actions.push(self.toggle_mute(n));
            ui.close();
        }
        let mut solo = self.is_solo(n);
        if ui.checkbox(&mut solo, "Solo").clicked() {
            actions.push(self.toggle_solo(n));
            ui.close();
        }
        ui.separator();
        if ui.button("Split here").clicked() {
            self.split(ui.ctx(), hz, actions);
            ui.close();
        }
        if ui.button("Copy this band to all bands").clicked() {
            actions.push(DeviceAction::CopyBand(self.parts.id, n).into());
            ui.close();
        }
        if ui.button("Remove band").clicked() {
            self.remove(ui.ctx(), n, actions);
            ui.close();
        }
    }
}
