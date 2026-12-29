//! The envelope graph above the knobs of its stages.

use eframe::egui::{Response, Ui, Vec2};
use sounder_ui::graphs::{EnvelopeEdit, envelope_editor};
use sounder_ui::snap;

use super::Knobs;
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::learn;

impl<L, A> Knobs<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the envelope graph with handles of the attack, decay, sustain and
    /// release parameters `stages`. A parameter `<name> curve` next to the
    /// attack parameter `<name> attack` gets the curve drag. Give the
    /// response of the graph and the curve value (`None` without a curve).
    pub fn envelope(
        &self,
        ui: &mut Ui,
        size: Vec2,
        stages: [usize; 4],
        actions: &mut Vec<Action>,
    ) -> (Response, Option<f32>) {
        let positions = stages.map(|i| self.infos[i].to_normalized(self.values[i]));
        let curve = self.curve_of(stages[0]);
        let curve_value = curve.map(|i| self.values[i]);
        let (response, edit) = envelope_editor(ui, size, positions, curve_value);
        let response = response.hint(if curve.is_some() {
            "Drag the points: the peak for the attack, the corner for the decay and the sustain, \
             the end for the release. Drag up or down inside the shape for the curve."
        } else {
            "Drag the points: the peak for the attack, the corner for the decay and the sustain, \
             the end for the release."
        });
        let part = |index: usize| Some((self.infos[index].name, (self.target.learn)(index)?));
        let parts: Vec<_> = (stages.into_iter().chain(curve).filter_map(part)).collect();
        learn::picture_menu(ui, &response, self.controller, &parts, actions);
        let change = match edit {
            Some(EnvelopeEdit::Stage(stage, position)) => {
                let index = stages[stage];
                Some((index, self.infos[index].from_normalized(position)))
            }
            Some(EnvelopeEdit::Curve(value)) => curve.map(|index| (index, value)),
            None => None,
        };
        let change = change.map(|(index, wanted)| {
            let (id, info) = (response.id.with(("hand", index)), &self.infos[index]);
            (
                index,
                snap::settle(ui, id, info, self.values[index], wanted),
            )
        });
        // No action while the value waits for its next step.
        let change = change.filter(|(index, value)| self.values[*index] != *value);
        actions.extend(change.map(|(index, value)| (self.target.action)(index, value)));
        (response, curve_value)
    }

    /// Give the curve parameter of the envelope whose attack is the parameter `attack`.
    fn curve_of(&self, attack: usize) -> Option<usize> {
        let attack = self.infos[attack].name;
        let prefix = attack
            .strip_suffix("attack")
            .or_else(|| attack.strip_suffix("Attack"))?;
        let name = format!("{prefix}curve");
        self.infos
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(&name))
    }
}
