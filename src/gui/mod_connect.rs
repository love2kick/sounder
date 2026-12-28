//! A new route of the Mod kit: a source of the rail goes onto a knob with a drop or with two clicks.

use eframe::egui::{self, Id, Response, Ui};
use sounder_modkit::{Route, Source};

use super::actions::{Action, SynthAction};
use super::mod_kit::{KitSource, KitView};
use super::{dnd, knob_link, knob_routes, mod_card, mod_colors, source_rail};

/// The amount of a route that a dropped chip makes.
const NEW_AMOUNT: f32 = 0.5;

/// Take a source of the rail for the knob of parameter `index`: a drop, or a
/// click while a source is armed (see [`crate::gui::source_rail::armed`]).
/// `response` is the knob, `place` its ID. Tell if the click made a route: then
/// it does nothing else.
///
/// A knob that takes the source shows a halo, and under the pointer a tag
/// `LFO 1 → Cutoff`. A new route opens the depth mode and the modulation card
/// ([`crate::gui::mod_card`]).
pub fn take_source(
    ui: &Ui,
    view: &KitView<'_>,
    response: &Response,
    (place, index): (Id, usize),
    actions: &mut Vec<Action>,
) -> bool {
    if !view.place.kit.is_target(index) {
        return false;
    }
    let dragged = egui::DragAndDrop::payload::<KitSource>(ui.ctx()).map(|source| source.0);
    let armed = source_rail::armed(ui.ctx(), view.owner);
    let Some(source) = dragged.or(armed) else {
        return false;
    };
    let over = response.contains_pointer();
    let color = mod_colors::kit(ui.visuals(), source);
    knob_link::halo(ui, response.rect, color, over);
    if over {
        let target = view.place.infos[index].name;
        knob_link::target_tag(
            ui.ctx(),
            response.rect,
            format!("{} → {target}", view.name(source)),
            color,
        );
    }
    if dnd::take::<KitSource>(response).is_some() {
        connect(ui.ctx(), view, source, (place, index), actions);
        return false;
    }
    if armed.is_none() || !response.clicked() {
        return false;
    }
    connect(ui.ctx(), view, source, (place, index), actions);
    // Shift keeps the source armed for more knobs.
    if !ui.input(|i| i.modifiers.shift) {
        source_rail::disarm(ui.ctx());
    }
    true
}

/// Make a route from `source` to parameter `index` and open its depth mode at
/// the knob `place`. A source that moves the knob already gets no second route:
/// the depth mode of its route opens.
fn connect(
    ctx: &egui::Context,
    view: &KitView<'_>,
    source: Source,
    (place, index): (Id, usize),
    actions: &mut Vec<Action>,
) {
    let old = view.routes_on(index).find(|(_, r)| r.source == source);
    let route = old.map_or(view.mods().routes.len(), |(route, _)| route);
    if old.is_none() {
        actions.push(Action::Synth(SynthAction::AddModRoute(
            view.owner,
            Route::new(source, index as u16, NEW_AMOUNT),
        )));
    }
    let id = knob_routes::RouteId::Kit {
        owner: view.owner,
        index: route,
        source,
    };
    mod_card::open(ctx, place, id, true);
}
