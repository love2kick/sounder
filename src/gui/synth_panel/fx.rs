//! The FX page: the chips of the effect chain and the knobs of its effects.

use eframe::egui::{Button, Id, RichText, Sense, Ui};
use sounder_dsp::synth2 as s2;
use sounder_engine::TrackId;

use super::Panel;
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the effect chain and the knobs of the effects that are on and of
    /// the selected effect.
    pub(super) fn fx_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let order = s2::chain_order(self.values);
        let selected_id = fx_id(self.track);
        let mut selected = ui
            .data(|d| d.get_temp::<s2::Fx>(selected_id))
            .unwrap_or(s2::Fx::Distortion);
        let moved = self.fx_chain(ui, &order, &mut selected, actions);
        ui.data_mut(|d| d.insert_temp(selected_id, selected));
        if let Some((from, to)) = moved
            && from != to
        {
            let changes = order_changes(&order, from, to);
            actions.push(InstrumentAction::Params(self.track, changes).into());
        }
        ui.horizontal_wrapped(|ui| {
            for fx in order {
                let on = self.values[fx.on_param()] > 0.5;
                if on || fx == selected {
                    self.fx_knobs(ui, fx, on, actions);
                    ui.separator();
                }
            }
        });
    }

    /// Show the row of the effect chain: a chip for each effect in the
    /// `order` of the chain and the buttons that move the effect `selected`.
    /// Give the move that the user made: the old and the new place.
    fn fx_chain(
        &self,
        ui: &mut Ui,
        order: &[s2::Fx; s2::FX_COUNT],
        selected: &mut s2::Fx,
        actions: &mut Vec<Action>,
    ) -> Option<(usize, usize)> {
        let row = ui.horizontal(|ui| {
            let mut moved = None;
            ui.label(RichText::new("Chain").small().strong())
                .hint("The effects after the voices, left to right. Drag a name to a new place.");
            for (place, fx) in order.iter().enumerate() {
                moved = self.fx_chip(ui, (place, *fx), selected, actions).or(moved);
                ui.add_space(2.0);
            }
            ui.separator();
            let at = order.iter().position(|fx| *fx == *selected).unwrap_or(0);
            if ui
                .add_enabled(at > 0, Button::new("◀").small())
                .hint("Move the selected effect one place to the left: it runs earlier")
                .clicked()
            {
                moved = Some((at, at - 1));
            }
            if ui
                .add_enabled(at + 1 < order.len(), Button::new("▶").small())
                .hint("Move the selected effect one place to the right: it runs later")
                .clicked()
            {
                moved = Some((at, at + 1));
            }
            moved
        });
        row.inner
    }

    /// Show the chip of the effect `fx` at `place`: the box turns it on or
    /// off, a click selects it, a drag moves it. Give the move of a chip that
    /// the user dropped here.
    fn fx_chip(
        &self,
        ui: &mut Ui,
        (place, fx): (usize, s2::Fx),
        selected: &mut s2::Fx,
        actions: &mut Vec<Action>,
    ) -> Option<(usize, usize)> {
        let on_index = fx.on_param();
        let mut on = self.values[on_index] > 0.5;
        let switch = ui
            .checkbox(&mut on, "")
            .hint_with(|| format!("Turn {} on or off", fx.name()));
        if self.knobs.attach(ui, &switch, on_index, actions) && switch.changed() {
            let value = if on { 1.0 } else { 0.0 };
            actions.push(InstrumentAction::Param(self.track, on_index, value).into());
        }
        let response = ui
            .selectable_label(*selected == fx, fx.name())
            .interact(Sense::drag())
            .hint("Click: show the knobs. Drag: move the effect in the chain.");
        response.dnd_set_drag_payload(place);
        if response.clicked() {
            *selected = fx;
        }
        let from = response.dnd_release_payload::<usize>()?;
        Some((*from, place))
    }

    /// Show the title and the knobs of the effect `fx`.
    fn fx_knobs(&self, ui: &mut Ui, fx: s2::Fx, on: bool, actions: &mut Vec<Action>) {
        let (_, knobs) = s2::fx_controls(fx);
        let columns = if knobs.len() > 4 { 3 } else { 2 };
        let title = if on {
            fx_title(fx).to_owned()
        } else {
            format!("{} (off)", fx_title(fx))
        };
        ui.vertical(|ui| {
            ui.label(RichText::new(title).small().strong());
            // The knob names drop the name of the effect.
            let key = match fx {
                s2::Fx::Filter => "FX filter",
                s2::Fx::Distortion => "Drive",
                fx => fx.name(),
            };
            self.grid(ui, key, knobs.iter().copied(), columns, actions);
        });
    }
}

/// Give the title of effect `fx` on the FX page.
fn fx_title(fx: s2::Fx) -> &'static str {
    match fx {
        s2::Fx::Hyper => "Hyper/Dimension",
        fx => fx.name(),
    }
}

/// Give the parameter changes that move the effect in place `from` of
/// `order` to place `to`: the order parameters that change.
fn order_changes(order: &[s2::Fx; s2::FX_COUNT], from: usize, to: usize) -> Vec<(usize, f32)> {
    let mut new = order.to_vec();
    let fx = new.remove(from);
    new.insert(to, fx);
    new.iter()
        .enumerate()
        .filter(|(place, fx)| order[*place] != **fx)
        .map(|(place, fx)| (s2::FX_SLOT1 + place, *fx as usize as f32))
        .collect()
}

/// Give the ID of the selected effect of the FX page of `track`.
pub(super) fn fx_id(track: TrackId) -> Id {
    Id::unique(("synth2 fx selected", track.0))
}

/// Give the effect with the knob of parameter `index`, or `None`.
pub(super) fn fx_of(index: usize) -> Option<s2::Fx> {
    s2::Fx::ALL
        .into_iter()
        .find(|fx| s2::fx_controls(*fx).1.contains(&index))
}
