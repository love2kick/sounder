//! The knobs and the buttons of the selected band and of the device.

use eframe::egui::{Button, Ui, Vec2, vec2};
use sounder_dsp::effects::distortion::{
    self, BAND, FilterKind, Kind, STATE_BYPASS, STATE_MUTE, STATE_ON,
};

use super::hints::{shape_hint, shaping_hint};
use super::{NO_DRIVE, NO_FEEDBACK, NO_FILTER, NO_GATE, Panel};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::panel_parts::{KNOB_GAP, KnobRules, PanelKnobs};
use crate::gui::track_controls::{self, SOLO_COLOR};

/// The size of a button of the selected band in points.
const BUTTON: Vec2 = vec2(66.0, 20.0);

impl Panel<'_> {
    /// Show the controls of the selected band and of the device.
    pub(super) fn controls(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let place = &BAND[n];
        let reasons = |index: usize| self.reason(n, index);
        let action = |index, value| {
            if index == place.kind {
                self.set_kind(n, Kind::from_value(value))
            } else {
                Action::Device(DeviceAction::Param(self.parts.id, index, value))
            }
        };
        let rules = KnobRules {
            salt: self.part_id("knobs", 0),
            action: &action,
            reasons: Some(&reasons),
        };
        self.parts.with_own_knobs(&rules, |knobs| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = KNOB_GAP;
                if self.both {
                    self.knob_row(ui, knobs, n, &page_controls(0, n), actions);
                    self.parts.mark(ui);
                    self.knob_row(ui, knobs, n, &page_controls(1, n), actions);
                } else {
                    let page = page_controls(self.page(ui.ctx()), n);
                    self.knob_row(ui, knobs, n, &page, actions);
                }
            });
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = KNOB_GAP;
                let band = [
                    (place.level, "Level"),
                    (place.pan, "Pan"),
                    (place.mix, "Mix"),
                ];
                self.knob_row(ui, knobs, n, &band, actions);
                ui.vertical(|ui| self.buttons(ui, knobs, n, actions));
                self.parts.mark(ui);
                let device = [
                    (distortion::INPUT, "Input"),
                    (distortion::OUTPUT, "Output"),
                    (distortion::MIX, "Mix all"),
                ];
                self.knob_row(ui, knobs, n, &device, actions);
            });
        });
    }

    /// Tell why a control of band `n` or of the device is dim, or `None`.
    fn reason(&self, n: usize, index: usize) -> Option<&'static str> {
        distortion::band_of(index)?;
        if let Some(reason) = self.off_reason(n) {
            return Some(reason);
        }
        let place = &BAND[n];
        let (values, infos) = (&self.parts.values, self.parts.infos);
        let curve = [place.drive, place.shape, place.bias].contains(&index);
        let tone = [place.cutoff, place.resonance].contains(&index);
        let gate = [place.gate_amount, place.gate_release].contains(&index);
        let ring = [place.feedback_freq, place.spread].contains(&index);
        if curve && self.kind(n) == Kind::Clean {
            Some(NO_DRIVE)
        } else if tone && FilterKind::from_value(values[place.filter]) == FilterKind::Off {
            Some(NO_FILTER)
        } else if gate && values[place.gate] <= infos[place.gate].min {
            Some(NO_GATE)
        } else if ring && values[place.feedback] <= 0.0 {
            Some(NO_FEEDBACK)
        } else {
            None
        }
    }

    /// Show a group of knobs with their labels. A knob of band `n` can have a hint.
    fn knob_row(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        n: usize,
        list: &[(usize, &str)],
        actions: &mut Vec<Action>,
    ) {
        let place = &BAND[n];
        for (index, label) in list {
            let response = knobs.control_labeled(ui, *index, label, actions);
            let hint = if *index == place.shape {
                Some(shape_hint(self.kind(n)))
            } else {
                shaping_hint(place, *index)
            };
            if let Some((response, hint)) = response.zip(hint) {
                response.hint(hint);
            }
        }
    }

    /// Show the buttons of the selected band in two rows.
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, n: usize, actions: &mut Vec<Action>) {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().interact_size.y = BUTTON.y;
        ui.spacing_mut().button_padding = vec2(4.0, 1.0);
        ui.add_space((self.parts.knob_height() - 2.0 * BUTTON.y - 4.0) / 2.0);
        let state = self.state(n);
        ui.horizontal(|ui| {
            let (text, hint) = if state == STATE_BYPASS {
                ("Bypass", "The band is bypassed: its part of the input goes through. Click to turn it on (Enter)")
            } else {
                ("On", "Turn the band on, or let its part of the input through (Enter)")
            };
            let button = Button::new(text).selected(state == STATE_ON);
            let on = ui.add_sized(BUTTON, button).hint(hint);
            if knobs.attach(ui, &on, BAND[n].state, actions) && on.clicked() {
                actions.push(self.toggle_on(n));
            }
            let button = Button::new("Mute").selected(state == STATE_MUTE);
            let hint = "Silence the band. The dry sound of \"Mix all\" stays";
            let mute = ui.add_sized(BUTTON, button).hint(hint);
            if knobs.attach(ui, &mute, BAND[n].state, actions) && mute.clicked() {
                actions.push(self.toggle_mute(n));
            }
        });
        ui.horizontal(|ui| {
            let solo = track_controls::button("Solo", self.is_solo(n), SOLO_COLOR, BUTTON);
            let hint = "Hear only this band. Click again to hear all bands. The solo is not a \
                        part of the project, and an export never has it";
            if ui.add_sized(BUTTON, solo).hint(hint).clicked() {
                actions.push(self.toggle_solo(n));
            }
            let remove = ui
                .add_sized(BUTTON, Button::new("Remove"))
                .hint("Remove the band (Delete). Its neighbor takes its range");
            if remove.clicked() {
                self.remove(ui.ctx(), n, actions);
            }
        });
    }
}

/// Give the controls of a page (see [`PAGES`]) of band `n`: the parameters
/// and their labels.
pub(super) fn page_controls(page: usize, n: usize) -> Vec<(usize, &'static str)> {
    let place = &BAND[n];
    if page == 0 {
        vec![
            (place.kind, "Type"),
            (place.drive, "Drive"),
            (place.shape, "Shape"),
            (place.bias, "Bias"),
            (place.filter, "Filter"),
            (place.cutoff, "Cutoff"),
            (place.resonance, "Reso"),
        ]
    } else {
        vec![
            (place.gate, "Gate"),
            (place.gate_amount, "Amount"),
            (place.gate_release, "Release"),
            (place.dynamics, "Dynamics"),
            (place.feedback, "Feedback"),
            (place.feedback_freq, "Freq"),
            (place.spread, "Spread"),
            (place.width, "Width"),
        ]
    }
}
