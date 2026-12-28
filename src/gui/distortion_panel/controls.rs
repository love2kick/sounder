//! The knobs and the buttons of the selected band and of the device.

use eframe::egui::{Button, Sense, Stroke, Ui, Vec2, vec2};
use sounder_dsp::effects::distortion::{
    self, BAND, FilterKind, Kind, STATE_BYPASS, STATE_MUTE, STATE_ON,
};
use sounder_model::LearnTarget;

use super::hints::{shape_hint, shaping_hint};
use super::{NO_DRIVE, NO_FEEDBACK, NO_FILTER, NO_GATE, Panel};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::params::{Knobs, MacroSource, ParamTarget};
use crate::gui::theme::Palette;
use crate::gui::track_controls::{self, SOLO_COLOR};

/// The size of a button of the selected band in points.
const BUTTON: Vec2 = vec2(66.0, 20.0);

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

impl Panel<'_> {
    /// Show the controls of the selected band and of the device.
    pub(super) fn controls(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let place = BAND[n];
        let id = self.id;
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Device(id, index)),
            action: |index, value| {
                if index == place.kind {
                    self.set_kind(n, Kind::from_value(value))
                } else {
                    Action::Device(DeviceAction::Param(id, index, value))
                }
            },
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let filter = FilterKind::from_value(self.values[place.filter]);
        let reasons = |index: usize| {
            distortion::band_of(index)?;
            self.off_reason(n).or_else(|| {
                let curve = [place.drive, place.shape, place.bias].contains(&index);
                let tone = [place.cutoff, place.resonance].contains(&index);
                let gate = [place.gate_amount, place.gate_release].contains(&index);
                let ring = [place.feedback_freq, place.spread].contains(&index);
                if curve && self.kind(n) == Kind::Clean {
                    Some(NO_DRIVE)
                } else if tone && filter == FilterKind::Off {
                    Some(NO_FILTER)
                } else if gate && self.values[place.gate] <= self.infos[place.gate].min {
                    Some(NO_GATE)
                } else if ring && self.values[place.feedback] <= 0.0 {
                    Some(NO_FEEDBACK)
                } else {
                    None
                }
            })
        };
        let salt = self.part_id("knobs", 0);
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .with_reasons(&reasons)
            .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        let row = |ui: &mut Ui, list: &[(usize, &str)], actions: &mut Vec<Action>| {
            for (index, label) in list {
                let response = knobs.control_labeled(ui, *index, label, actions);
                let hint = if *index == place.shape {
                    Some(shape_hint(self.kind(n)))
                } else {
                    shaping_hint(&place, *index)
                };
                if let Some((response, hint)) = response.zip(hint) {
                    response.hint(hint);
                }
            }
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = KNOB_GAP;
            if self.both {
                row(ui, &page_controls(0, n), actions);
                self.device_mark(ui);
                row(ui, &page_controls(1, n), actions);
            } else {
                row(ui, &page_controls(self.page(ui.ctx()), n), actions);
            }
        });
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = KNOB_GAP;
            let band = [
                (place.level, "Level"),
                (place.pan, "Pan"),
                (place.mix, "Mix"),
            ];
            row(ui, &band, actions);
            ui.vertical(|ui| self.buttons(ui, n, actions));
            self.device_mark(ui);
            let device = [
                (distortion::INPUT, "Input"),
                (distortion::OUTPUT, "Output"),
                (distortion::MIX, "Mix all"),
            ];
            row(ui, &device, actions);
        });
    }

    /// Paint the line between the values of the band and of the device.
    fn device_mark(&self, ui: &mut Ui) {
        let size = vec2(MARK, self.knob_height());
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
        ui.painter().vline(rect.center().x, rect.y_range(), line);
    }

    /// Show the buttons of the selected band in two rows.
    fn buttons(&self, ui: &mut Ui, n: usize, actions: &mut Vec<Action>) {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().interact_size.y = BUTTON.y;
        ui.spacing_mut().button_padding = vec2(4.0, 1.0);
        ui.add_space((self.knob_height() - 2.0 * BUTTON.y - 4.0) / 2.0);
        let state = self.state(n);
        ui.horizontal(|ui| {
            let (text, hint) = if state == STATE_BYPASS {
                ("Bypass", "The band is bypassed: its part of the input goes through. Click to turn it on (Enter)")
            } else {
                ("On", "Turn the band on, or let its part of the input through (Enter)")
            };
            let button = Button::new(text).selected(state == STATE_ON);
            if ui.add_sized(BUTTON, button).hint(hint).clicked() {
                actions.push(self.toggle_on(n));
            }
            let button = Button::new("Mute").selected(state == STATE_MUTE);
            let hint = "Silence the band. The dry sound of \"Mix all\" stays";
            if ui.add_sized(BUTTON, button).hint(hint).clicked() {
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
