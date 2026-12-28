//! The routes on a knob: what their rings, their card and their tooltip show.
//!
//! A route moves a knob: a route of the Mod kit of a synth, or a target of a
//! modulator in the device chain. Both kinds are a [`CardRoute`] here.

use std::borrow::Cow;

use eframe::egui::{Color32, Ui};
use sounder_engine::DeviceId;
use sounder_model::{AutomationTarget, LearnTarget};
use sounder_modkit::Source;
use sounder_ui::format::signed_percent;

use super::actions::{Action, DeviceAction, ModulationAction};
use super::mod_kit::KitView;
use super::{mod_colors, source_rail};
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, ModulationView};

/// The length of a dash of a ring with the second mark 1, as a part of the dial.
const DASH: f32 = 0.09;

/// The gap between two dashes of a ring, as a part of the dial.
const DASH_GAP: f32 = 0.04;

/// The route that a card edits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RouteId {
    /// Route `index` of the Mod kit of an instrument. The source tells if the
    /// index still names the same route after a change of the list.
    Kit {
        /// The instrument.
        owner: ModOwner,
        /// The index in the route list of the kit.
        index: usize,
        /// The source of the route.
        source: Source,
    },
    /// The target of a modulator in the device chain.
    Chain(DeviceId, AutomationTarget),
}

/// One route on a knob with what its ring and its card show.
#[derive(Debug, Clone)]
pub struct CardRoute {
    /// The route.
    pub id: RouteId,
    /// The name of the source, for example `LFO 1`.
    pub source: Cow<'static, str>,
    /// The color of the source.
    pub color: Color32,
    /// The second mark: the number of other sources on the knob before this one with
    /// the same color. The ring of a route with a mark has gaps.
    pub mark: usize,
    /// The depth from -1 to 1.
    pub amount: f32,
    /// Tells if the route moves the knob to both sides of its value.
    pub both_sides: bool,
    /// The polarity switch, or `None` if the source alone sets the polarity.
    pub bipolar: Option<bool>,
    /// The on switch: of a route of the Mod kit, or of a chain modulator with all its
    /// targets.
    pub on: bool,
    /// The change of the knob position now, or `None` without a live value.
    pub now: Option<f32>,
}

/// A change that the card makes.
#[derive(Debug, Clone, Copy)]
pub(super) enum Edit {
    Amount(f32),
    Bipolar(bool),
    On(bool),
    Remove,
}

impl CardRoute {
    /// Push the action of `edit`. `kit` is the Mod kit of the knob.
    pub(super) fn push(&self, edit: Edit, kit: Option<&KitView<'_>>, actions: &mut Vec<Action>) {
        match (self.id, kit) {
            (RouteId::Kit { index, .. }, Some(view)) => view.edit(actions, |m| match edit {
                Edit::Amount(amount) => m.routes[index].amount = amount,
                Edit::Bipolar(bipolar) => m.routes[index].bipolar = bipolar,
                Edit::On(on) => m.routes[index].on = on,
                Edit::Remove => m.remove_route(index),
            }),
            (RouteId::Chain(device, target), _) => actions.push(match edit {
                Edit::Amount(amount) => {
                    Action::Modulation(ModulationAction::Amount(device, target, Some(amount)))
                }
                Edit::Bipolar(bipolar) => {
                    Action::Modulation(ModulationAction::Polarity(device, target, bipolar))
                }
                Edit::On(on) => Action::Device(DeviceAction::Bypass(device, !on)),
                Edit::Remove => Action::Modulation(ModulationAction::Amount(device, target, None)),
            }),
            (RouteId::Kit { .. }, None) => {}
        }
    }

    /// Make the route of a target of a chain modulator with the name `source`.
    pub fn of_chain(
        ui: &Ui,
        controller: &Controller,
        view: &ModulationView,
        source: Cow<'static, str>,
    ) -> Self {
        Self {
            id: RouteId::Chain(view.source, view.target),
            source,
            color: mod_colors::chain(ui.visuals(), controller, view.source),
            mark: 0,
            amount: view.amount,
            both_sides: view.bipolar,
            bipolar: Some(view.bipolar),
            on: view.on,
            now: view.on.then_some(view.amount * view.output),
        }
    }

    /// Give the lowest and the highest position (0 to 1) that the route gives a
    /// control at `position`.
    pub fn range(&self, position: f32) -> (f32, f32) {
        let end = position + self.amount;
        let start = if self.both_sides {
            position - self.amount
        } else {
            position
        };
        (start.min(end).max(0.0), start.max(end).min(1.0))
    }

    /// Give the color of the ring: pale for a route that is off.
    pub fn shown_color(&self) -> Color32 {
        if self.on {
            self.color
        } else {
            self.color.gamma_multiply(0.3)
        }
    }

    /// Give the values that the route reaches from `position`: `Low-pass to Notch`.
    /// `text_at` gives the value text at a position.
    pub(super) fn range_text(&self, position: f32, text_at: &dyn Fn(f32) -> String) -> String {
        if !self.on {
            return "off".to_owned();
        }
        let (low, high) = self.range(position);
        let (low, high) = (text_at(low), text_at(high));
        if low == high {
            format!("stays at {low}, the depth is too small")
        } else {
            format!("{low} to {high}")
        }
    }
}

/// Give the routes on a knob from the inner ring to the outer ring: the
/// routes of the Mod kit `kit` on parameter `index`, then the chain
/// modulators that move the control `learn`.
pub fn routes(
    ui: &Ui,
    controller: &Controller,
    kit: Option<&KitView<'_>>,
    index: usize,
    learn: Option<LearnTarget>,
) -> Vec<CardRoute> {
    let kit_routes = kit.into_iter().flat_map(|view| {
        view.routes_on(index).map(|(index, route)| {
            let fixed = route.source.is_bipolar();
            let value = source_rail::live_value(view, route.source).filter(|_| route.on);
            CardRoute {
                id: RouteId::Kit {
                    owner: view.owner,
                    index,
                    source: route.source,
                },
                source: Cow::Borrowed(view.name(route.source)),
                color: mod_colors::kit(ui.visuals(), route.source),
                mark: 0,
                amount: route.amount,
                both_sides: route.bipolar || fixed,
                bipolar: (!fixed).then_some(route.bipolar),
                on: route.on,
                now: value.map(|value| route.amount * route.shaped(value)),
            }
        })
    });
    let chain = learn
        .into_iter()
        .flat_map(|learn| controller.modulations_on(learn))
        .map(|view| {
            let name = chain_name(controller.device_label(view.source), kit.is_some());
            CardRoute::of_chain(ui, controller, &view, name)
        });
    let mut routes: Vec<CardRoute> = kit_routes.chain(chain).collect();
    set_marks(&mut routes);
    routes
}

/// Give the name of a chain modulator on a knob. The kit of a synth has an
/// "LFO 1" too, so on its knobs (`kit`) the name tells the place.
fn chain_name(name: String, kit: bool) -> Cow<'static, str> {
    if kit {
        format!("{name} (chain)").into()
    } else {
        name.into()
    }
}

/// Give each source on a knob its second mark: two sources with the same
/// color have different marks, and the routes of one source have the same.
fn set_marks(routes: &mut [CardRoute]) {
    for n in 1..routes.len() {
        let (before, rest) = routes.split_at_mut(n);
        let route = &mut rest[0];
        let alike = || before.iter().filter(|r| r.color == route.color);
        let known = alike().find(|r| r.source == route.source).map(|r| r.mark);
        route.mark = known.unwrap_or_else(|| alike().map(|r| r.mark + 1).max().unwrap_or(0));
    }
}

/// Give the parts (start, length) of a ring over `range` (low, high) with the
/// second mark `mark`: one part without a mark, else dashes, shorter for each
/// higher mark.
pub fn ring_parts((low, high): (f32, f32), mark: usize) -> Vec<(f32, f32)> {
    if mark == 0 {
        return vec![(low, high - low)];
    }
    let dash = DASH / mark as f32;
    let count = ((high - low) / (dash + DASH_GAP)).ceil().max(1.0) as usize;
    (0..count)
        .map(|n| low + n as f32 * (dash + DASH_GAP))
        .map(|start| (start, dash.min(high - start)))
        .collect()
}

/// Give a line for each of `routes` of a control at `position`: the source, the depth
/// and the values that it reaches, `LFO 1 +50 %: 200 Hz to 2 kHz`.
pub fn route_lines(routes: &[CardRoute], position: f32, text_at: &dyn Fn(f32) -> String) -> String {
    let line = |route: &CardRoute| {
        let amount = signed_percent(route.amount);
        let range = route.range_text(position, text_at);
        format!("{} {amount}: {range}\n", route.source)
    };
    routes.iter().map(line).collect()
}

/// Give the lines of the tooltip of a knob at `position` that list `routes`.
pub fn tooltip(routes: &[CardRoute], position: f32, text_at: &dyn Fn(f32) -> String) -> String {
    if routes.is_empty() {
        return String::new();
    }
    let mut text = route_lines(routes, position, text_at);
    text.push_str("Click a ring to change its modulation. Alt + drag: the depth.\n");
    text
}

#[cfg(test)]
mod tests;
