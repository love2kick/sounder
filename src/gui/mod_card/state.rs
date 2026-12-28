//! The open card or the depth mode in the egui memory.

use eframe::egui::{Context, Id, Rect, Ui};
use sounder_engine::DeviceId;

use crate::gui::knob_routes::{CardRoute, RouteId};

/// The open card or the depth mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Open {
    /// The knob or the row that shows the card.
    pub(super) place: Id,
    pub(super) route: RouteId,
    /// Tells if the card shows. An Alt+drag shows no card.
    pub(super) card: bool,
    /// The time of the last movement in the depth mode, or `None` outside it.
    pub(super) depth: Option<f64>,
    /// Tells if an Alt+drag changes the depth now.
    pub(super) alt: bool,
    /// The rectangle of the card in the last frame.
    pub(super) rect: Rect,
    /// The pass that showed the place last. An older one ends the card: the
    /// user went to another page or track.
    pub(super) pass: u64,
}

impl Open {
    /// Tell if a drag on the knob changes the depth.
    pub(super) fn takes_drag(&self) -> bool {
        self.depth.is_some() || self.alt
    }
}

/// Give the ID of the [`Open`] in the egui memory.
fn open_id() -> Id {
    Id::unique("modulation card")
}

/// Give the open card or the depth mode of `place`, or `None`.
pub(super) fn state(ctx: &Context, place: Id) -> Option<Open> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Option<Open>>(open_id()))
        .flatten()
        .filter(|open| open.place == place && pass <= open.pass + 1)
}

/// Keep the state `open`, or end the card with `None`.
pub(super) fn keep(ctx: &Context, open: Option<Open>) {
    let pass = ctx.cumulative_pass_nr();
    let open = open.map(|open| Open { pass, ..open });
    ctx.data_mut(|d| d.insert_temp(open_id(), open));
}

/// Open the card of `route` at `place`. With `depth`, a drag on the knob
/// changes the depth (the depth mode). The route can be one that an action
/// of this frame makes: the next frame checks that it exists.
pub fn open(ctx: &Context, place: Id, route: RouteId, depth: bool) {
    let now = ctx.input(|i| i.time);
    let open = Open {
        place,
        route,
        card: true,
        depth: depth.then_some(now),
        alt: false,
        rect: Rect::NOTHING,
        pass: 0,
    };
    keep(ctx, Some(open));
}

/// Tell if the card and the depth mode take the clicks and the drags of the
/// knob `place` with `routes`: then the knob keeps its value.
pub fn takes_drag(ui: &Ui, place: Id, routes: &[CardRoute]) -> bool {
    !routes.is_empty()
        && (ui.input(|i| i.modifiers.alt)
            || state(ui.ctx(), place).is_some_and(|open| open.takes_drag()))
}

/// Tell if the open card edits a target of the modulator `device`: a new
/// modulator with its card on a knob must not take the view from the knob.
pub fn edits_device(ctx: &Context, device: DeviceId) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Option<Open>>(open_id()))
        .flatten()
        .is_some_and(|open| {
            pass <= open.pass + 1 && matches!(open.route, RouteId::Chain(id, _) if id == device)
        })
}

/// Tell if the depth mode is on for a knob.
#[cfg(test)]
pub fn depth_mode(ctx: &Context) -> bool {
    test_state(ctx).is_some_and(|open| open.depth.is_some())
}

/// Give the rectangle of the open card, or `None`.
#[cfg(test)]
pub fn card_rect(ctx: &Context) -> Option<Rect> {
    test_state(ctx)
        .filter(|open| open.card)
        .map(|open| open.rect)
}

/// Give the state of any place.
#[cfg(test)]
fn test_state(ctx: &Context) -> Option<Open> {
    let place = ctx
        .data(|d| d.get_temp::<Option<Open>>(open_id()))
        .flatten()?
        .place;
    state(ctx, place)
}
