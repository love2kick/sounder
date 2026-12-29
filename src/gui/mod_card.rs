//! The modulation card and the depth mode of a knob (phase 126).
//!
//! A route moves a knob ([`super::knob_routes`]): a route of the Mod kit of a synth, or a target of
//! a modulator in the device chain. Both kinds have the same editor here.
//!
//! - The rings: each route shows an arc outside the dial and, while its
//!   source has a live value, a dot at the modulated value. A click on a ring
//!   opens the card. The knob itself takes a click on the dial or the texts.
//! - The card ([`show_card`]): `LFO 1 → Cutoff`, the depth, the polarity, the
//!   on switch, a button that shows the source and `Remove`. A knob with more
//!   routes shows a button for each source at the top.
//! - The depth mode: after a new route a vertical drag on the knob changes the
//!   depth of the route, not the value of the knob. `Esc`, a press outside the
//!   knob and the card, or [`DEPTH_IDLE`] seconds without a movement end it.
//! - Alt+drag on a knob changes the depth of its newest route at any time.
//!
//! One card is open at a time. Its state is in the egui memory and ends when
//! its knob is not on the screen or its route is gone.

use eframe::egui::{
    self, Align2, Color32, Context, Id, Key, Modifiers, Pos2, Rect, Response, Ui, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_ui::format::signed_percent;
use sounder_ui::knob::{self, KnobStyle};
use sounder_ui::snap::{self, AMOUNT};

use self::card::{Card, show_card};
use self::state::{Open, keep, state};
use super::actions::Action;
use super::knob_routes::{CardRoute, Edit, RouteId, ring_parts};
use super::mod_kit::KitView;
use super::mod_steps::Bars;
use super::small_font;

mod card;
mod state;

pub use self::card::{row_card, take_device};
#[cfg(test)]
pub use self::state::{card_rect, depth_mode};
pub use self::state::{edits_device, open, takes_drag};

/// The time in seconds without a movement after which the depth mode ends.
pub const DEPTH_IDLE: f64 = 3.0;

/// The width of the ring of the route that the depth mode edits, in points.
const DEPTH_RING: f32 = 4.0;

/// A knob that shows its routes.
pub struct Spot<'a> {
    /// The ID of the knob.
    pub id: Id,
    /// The parameter.
    pub info: &'a ParamInfo,
    /// The knob.
    pub response: &'a Response,
    /// The bars of a list or a button, or `None` for a knob with rings.
    pub bars: Option<&'a Bars>,
    /// The position of the knob from 0 to 1.
    pub position: f32,
    /// The look of the knob.
    pub style: KnobStyle,
}

/// Show the rings of `routes` on a knob, its depth mode and its card, and take
/// the clicks on the rings and the depth drags. Tell if a click was on a ring:
/// then it does nothing else.
pub fn knob(
    ui: &Ui,
    spot: &Spot<'_>,
    routes: &[CardRoute],
    kit: Option<&KitView<'_>>,
    actions: &mut Vec<Action>,
) -> bool {
    let ctx = ui.ctx();
    let before = state(ctx, spot.id);
    if routes.is_empty() {
        if before.is_some() {
            keep(ctx, None);
        }
        return false;
    }
    let mut open = before.filter(|open| {
        routes.iter().any(|r| r.id == open.route) && !closes(ctx, open, spot.response.rect)
    });
    let clicked = ring_click(ui, spot, routes, &mut open);
    depth_drag(ui, spot, routes, &mut open, kit, actions);
    paint_rings(ui, spot, routes, open.as_ref());
    if let Some(state) = &mut open {
        idle(ctx, state, spot.response);
        let card = Card {
            anchor: spot.response.rect,
            name: spot.info.name,
            position: spot.position,
            text_at: &|position| spot.info.format(spot.info.from_normalized(position)),
            is_control: true,
        };
        let shown = !state.card || show_card(ui, state, &card, routes, kit, actions);
        open = open.filter(|_| shown);
    }
    if before.is_some() || open.is_some() {
        keep(ctx, open);
    }
    clicked
}

/// Open the card for a click on a ring, and tell if there was one. A
/// double-click sets the default value of the knob: it closes the card that
/// its first click opened.
fn ring_click(ui: &Ui, spot: &Spot<'_>, routes: &[CardRoute], open: &mut Option<Open>) -> bool {
    let response = spot.response;
    let rings = if spot.bars.is_some() { 0 } else { routes.len() };
    let ring = |pos: Option<Pos2>| knob::ring_at(response.rect, pos?, rings);
    if response.hovered() && ring(response.hover_pos()).is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let depth = open.is_some_and(|open| open.depth.is_some());
    if let Some(bar) = spot.bars.and_then(|bars| bars.clicked) {
        open_ring(ui, spot, routes[bar].id, open);
        return true;
    }
    if spot.bars.is_some() {
        return false;
    }
    if response.double_clicked() && !depth {
        *open = None;
        return false;
    }
    let Some(ring) = ring(response.interact_pointer_pos()).filter(|_| response.clicked()) else {
        return false;
    };
    open_ring(ui, spot, routes[ring].id, open);
    true
}

/// Show `route` in the card of a control: the open one, or a new one.
fn open_ring(ui: &Ui, spot: &Spot<'_>, route: RouteId, open: &mut Option<Open>) {
    match open {
        Some(open) => {
            open.route = route;
            open.card = true;
        }
        None => {
            self::open(ui.ctx(), spot.id, route, false);
            *open = state(ui.ctx(), spot.id);
        }
    }
}

/// Change the depth of the route with a drag on the knob: in the depth mode,
/// or with Alt (then of the newest route, the outer ring, if no card is open).
fn depth_drag(
    ui: &Ui,
    spot: &Spot<'_>,
    routes: &[CardRoute],
    open: &mut Option<Open>,
    kit: Option<&KitView<'_>>,
    actions: &mut Vec<Action>,
) {
    let response = spot.response;
    if response.drag_stopped() {
        *open = open.filter(|open| open.card || open.depth.is_some());
        if let Some(open) = open {
            open.alt = false;
        }
        return;
    }
    if !response.dragged() {
        return;
    }
    let (alt, fine) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
    if alt && !open.is_some_and(|open| open.takes_drag()) {
        match (open.as_mut(), routes.last()) {
            (Some(open), _) => open.alt = true,
            (None, Some(newest)) => {
                *open = Some(Open {
                    place: spot.id,
                    route: newest.id,
                    card: false,
                    depth: None,
                    alt: true,
                    rect: Rect::NOTHING,
                    pass: 0,
                });
            }
            (None, None) => {}
        }
    }
    let Some(open) = open.filter(Open::takes_drag) else {
        return;
    };
    // The first frame of a drag has the way from the press too: egui waits
    // some points before it calls the movement a drag.
    let delta = if response.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin());
        let way = origin.zip(response.interact_pointer_pos());
        way.map_or(0.0, |(from, to)| knob::position_delta(to.y - from.y, fine))
    } else {
        knob::drag_delta(response, fine)
    };
    if delta != 0.0
        && let Some(route) = routes.iter().find(|r| r.id == open.route)
    {
        // The depth has the speed of the knob: the full way is one direction.
        let id = spot.id.with("depth");
        if let Some(amount) = snap::moved(ui, id, &AMOUNT, route.amount, delta / 2.0) {
            route.push(Edit::Amount(amount), kit, actions);
        }
    }
}

/// Tell if this frame ends the card: `Esc`, or a press outside `anchor` and the card.
fn closes(ctx: &Context, open: &Open, anchor: Rect) -> bool {
    let press = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| (i.pointer.interact_pos(), i.pointer.secondary_pressed()))
    });
    let outside = press.is_some_and(|(pos, secondary)| {
        // A right-click on the knob opens its menu: the card makes room.
        pos.is_none_or(|pos| !(open.rect.contains(pos) || anchor.contains(pos) && !secondary))
    });
    outside || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
}

/// End the depth mode after [`DEPTH_IDLE`] seconds without a movement on the
/// knob or the card. The card stays open.
fn idle(ctx: &Context, open: &mut Open, response: &Response) {
    let Some(last) = &mut open.depth else { return };
    let (now, moves, pos) = ctx.input(|i| {
        let moves = i.pointer.is_moving() || i.pointer.any_down();
        (i.time, moves, i.pointer.latest_pos())
    });
    let over = pos.is_some_and(|pos| open.rect.contains(pos)) || response.contains_pointer();
    if response.dragged() || (moves && over) {
        *last = now;
    }
    let left = DEPTH_IDLE - (now - *last);
    if left <= 0.0 {
        open.depth = None;
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
}

/// Paint the rings and the live dots, and the depth of the route that a drag changes.
fn paint_rings(ui: &Ui, spot: &Spot<'_>, routes: &[CardRoute], open: Option<&Open>) {
    let rect = spot.response.rect;
    if !ui.is_rect_visible(rect) {
        return;
    }
    let active = open.map(|open| open.route);
    let turning = open.is_some_and(Open::takes_drag);
    if let Some(bars) = spot.bars {
        let turned = active.filter(|_| turning);
        bars.paint(ui, routes, spot.position, turned);
        if let Some(route) = routes.iter().find(|route| turned == Some(route.id)) {
            depth_text(ui, rect, route);
        }
        return;
    }
    let normal = if spot.response.hovered() {
        knob::RING_WIDTH_HOVER
    } else {
        knob::RING_WIDTH
    };
    for (ring, route) in routes.iter().enumerate() {
        let turned = turning && active == Some(route.id);
        let width = if turned { DEPTH_RING } else { normal };
        let color = route.shown_color();
        if turned {
            let track = route.color.gamma_multiply(0.25);
            knob::modulation_ring(ui, rect, (0.0, 1.0), track, ring, width);
        }
        for part in ring_parts(route.range(spot.position), route.mark) {
            knob::modulation_ring(ui, rect, part, color, ring, width);
        }
        if let Some(now) = route.now {
            let at = (spot.position + now).clamp(0.0, 1.0);
            knob::modulation_dot(ui, rect, at, color, ring);
        }
        if turned {
            depth_text(ui, knob::value_row(rect, &spot.style), route);
        }
    }
}

/// Paint `depth +50 %` over the value text of the control in `row`. Nothing moves.
fn depth_text(ui: &Ui, row: Rect, route: &CardRoute) {
    let font = egui::FontId::proportional(small_font(ui.style()).size);
    let layout = |text: String| {
        ui.painter()
            .layout_no_wrap(text, font.clone(), Color32::BLACK)
    };
    // One width for all values: the tag does not jump during the drag.
    let widest = layout("depth -100 %".to_owned()).size();
    let text = layout(format!("depth {}", signed_percent(route.amount)));
    let tag = Rect::from_center_size(row.center(), widest + vec2(4.0, 1.0));
    ui.painter().rect_filled(tag, 3.0, route.color);
    let at = Align2::CENTER_CENTER.anchor_size(tag.center(), text.size());
    ui.painter().galley(at.min, text, Color32::BLACK);
}
