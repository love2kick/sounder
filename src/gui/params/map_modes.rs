//! The map modes: a click on a control makes it the target of a modulator or starts its learn.

use eframe::egui::{self, Id, Response, Ui};
use sounder_dsp::ParamInfo;

use super::Knobs;
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, MidiAction, ModulationAction};
use crate::gui::{knob_link, knob_routes, mod_card, mod_colors};

impl<L, A> Knobs<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Tell if a click on the control with the MIDI target `learn` makes it a target of
    /// the modulator in the map mode.
    pub(super) fn is_mapped(&self, learn: Option<LearnTarget>) -> bool {
        learn.is_some_and(|learn| self.controller.mapping_target(learn).is_some())
    }

    /// The map mode of a modulator: a frame in its color, and a click makes the target. Give
    /// `false` if no modulator waits for this control. `place` is the ID of the control.
    pub(super) fn map_modulator(
        &self,
        ui: &Ui,
        response: &Response,
        (place, info): (Id, &ParamInfo),
        learn: Option<LearnTarget>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let found = learn.and_then(|learn| Some((learn, self.controller.mapping_target(learn)?)));
        let Some((learn, (modulator, target))) = found else {
            return false;
        };
        let color = mod_colors::chain(ui.visuals(), self.controller, modulator);
        knob_link::halo(ui, response.rect, color, response.contains_pointer());
        if response.contains_pointer() {
            let source = self.controller.device_label(modulator);
            let text = format!("{source} → {}", info.name);
            knob_link::target_tag(ui.ctx(), response.rect, text, color);
        }
        if response.clicked() {
            // The click maps: no text field after it.
            ui.data_mut(|d| d.remove::<f64>(place.with("pending click")));
            actions.push(ModulationAction::MapControl(learn).into());
            let route = knob_routes::RouteId::Chain(modulator, target);
            mod_card::open(ui.ctx(), place, route, true);
        }
        true
    }

    /// Map mode: a control with a MIDI target has a frame, and a click starts
    /// its learn. Give `true` in this mode.
    pub(super) fn map_mode(
        &self,
        ui: &Ui,
        response: &Response,
        learn: LearnTarget,
        actions: &mut Vec<Action>,
    ) -> bool {
        if !self.controller.map_mode() {
            return false;
        }
        let waiting = self.controller.learn_waiting() == Some(learn);
        let color = if waiting {
            crate::gui::theme::Palette::of_ui(ui).warning
        } else {
            egui::Color32::from_rgb(90, 150, 255)
        };
        ui.painter().rect_stroke(
            response.rect.expand(1.0),
            3.0,
            egui::Stroke::new(1.5, color),
            egui::StrokeKind::Outside,
        );
        if response.clicked() {
            actions.push(MidiAction::Learn(learn).into());
        }
        true
    }
}
