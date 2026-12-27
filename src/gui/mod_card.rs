//! The modulation card and the depth mode of a knob (phase 126).
//!
//! A route moves a knob: a route of the Mod kit of a synth, or a target of a
//! modulator in the device chain. Both kinds have the same editor here.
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

use std::borrow::Cow;

use eframe::egui::{
    self, Align2, Color32, Context, Id, Key, LayerId, Modifiers, Order, Popup, PopupCloseBehavior,
    Pos2, Rect, RectAlign, Response, RichText, Ui, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_engine::DeviceId;
use sounder_model::{AutomationTarget, LearnTarget};
use sounder_modkit::Source;
use sounder_ui::cell;
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};
use sounder_ui::knob::{self, KnobStyle};

use super::actions::{Action, DeviceAction, ModulationAction};
use super::info::Hint;
use super::mod_colors;
use super::mod_kit::KitView;
use super::mod_steps::Bars;
use super::source_rail;
use crate::controller::mods::ModOwner;
use crate::controller::{Controller, ModulationView, ValueScale};

/// The time in seconds without a movement after which the depth mode ends.
pub const DEPTH_IDLE: f64 = 3.0;

/// The width of the contents of the card in points.
const CARD_WIDTH: f32 = 236.0;

/// The width of the ring of the route that the depth mode edits, in points.
const DEPTH_RING: f32 = 4.0;

/// The length of a dash of a ring with the second mark 1, as a part of the dial.
const DASH: f32 = 0.09;

/// The gap between two dashes of a ring, as a part of the dial.
const DASH_GAP: f32 = 0.04;

/// The space between the knob and the card in points.
const CARD_GAP: f32 = 6.0;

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
enum Edit {
    Amount(f32),
    Bipolar(bool),
    On(bool),
    Remove,
}

impl CardRoute {
    /// Push the action of `edit`. `kit` is the Mod kit of the knob.
    fn push(&self, edit: Edit, kit: Option<&KitView<'_>>, actions: &mut Vec<Action>) {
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
    fn range_text(&self, position: f32, text_at: &dyn Fn(f32) -> String) -> String {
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

/// The open card or the depth mode.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Open {
    /// The knob or the row that shows the card.
    place: Id,
    route: RouteId,
    /// Tells if the card shows. An Alt+drag shows no card.
    card: bool,
    /// The time of the last movement in the depth mode, or `None` outside it.
    depth: Option<f64>,
    /// Tells if an Alt+drag changes the depth now.
    alt: bool,
    /// The rectangle of the card in the last frame.
    rect: Rect,
    /// The pass that showed the place last. An older one ends the card: the
    /// user went to another page or track.
    pass: u64,
}

impl Open {
    /// Tell if a drag on the knob changes the depth.
    fn takes_drag(&self) -> bool {
        self.depth.is_some() || self.alt
    }
}

/// Give the ID of the [`Open`] in the egui memory.
fn open_id() -> Id {
    Id::unique("modulation card")
}

/// Give the open card or the depth mode of `place`, or `None`.
fn state(ctx: &Context, place: Id) -> Option<Open> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Option<Open>>(open_id()))
        .flatten()
        .filter(|open| open.place == place && pass <= open.pass + 1)
}

/// Keep the state `open`, or end the card with `None`.
fn keep(ctx: &Context, open: Option<Open>) {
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

/// What a card tells about its control.
struct Card<'a> {
    /// The place of the control: the card is next to it.
    anchor: Rect,
    /// The name of the parameter.
    name: &'a str,
    /// The position of the control from 0 to 1.
    position: f32,
    /// The value text at a position.
    text_at: &'a dyn Fn(f32) -> String,
    /// Tells if the control is a knob or a list. A row of a modulator box is not one.
    is_control: bool,
}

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
        let amount = (route.amount + delta).clamp(-1.0, 1.0);
        route.push(Edit::Amount(amount), kit, actions);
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
    let font = egui::FontId::proportional(super::small_font(ui.style()).size);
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

/// Paint `text` on a tag in `color` above `rect`, over all other parts of the
/// window: what a click or a drop on the knob in `rect` makes.
pub fn target_tag(ctx: &Context, rect: Rect, text: String, color: Color32) {
    let layer = LayerId::new(Order::Tooltip, Id::unique("modulation target tag"));
    let painter = ctx.layer_painter(layer);
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::BLACK);
    let size = galley.size() + vec2(10.0, 4.0);
    let center = rect.center_top() - vec2(0.0, size.y / 2.0 + 3.0);
    let screen = ctx.content_rect();
    let x = center.x.clamp(
        screen.left() + size.x / 2.0,
        (screen.right() - size.x / 2.0).max(screen.left() + size.x / 2.0),
    );
    let tag = Rect::from_center_size(egui::pos2(x, center.y), size);
    painter.rect_filled(tag, 4.0, color);
    painter.galley(tag.min + vec2(5.0, 2.0), galley, Color32::BLACK);
}

/// Show the card of a row that lists the target of a chain modulator (it has
/// no knob, so no depth mode). `anchor` is the row and `name` the target. `target` is its
/// scale and its value, or `None` for a target that is gone.
pub fn row_card(
    ui: &Ui,
    place: Id,
    (anchor, name): (Rect, &str),
    target: Option<(ValueScale, f32)>,
    route: &CardRoute,
    actions: &mut Vec<Action>,
) {
    let ctx = ui.ctx();
    let Some(mut open) = state(ctx, place) else {
        return;
    };
    let routes = std::slice::from_ref(route);
    let card = Card {
        anchor,
        name,
        position: target.map_or(0.0, |(scale, value)| scale.position_of(value)),
        text_at: &|position| {
            target.map_or_else(
                || "—".to_owned(),
                |(scale, _)| scale.format(scale.value_at(position)),
            )
        },
        is_control: false,
    };
    let shown = open.route == route.id
        && !closes(ctx, &open, anchor)
        && show_card(ui, &mut open, &card, routes, None, actions);
    keep(ctx, shown.then_some(open));
}

/// Show the card of the open route next to its control, but never on it. Give
/// `false` when the card closes.
fn show_card(
    ui: &Ui,
    open: &mut Open,
    card: &Card<'_>,
    routes: &[CardRoute],
    kit: Option<&KitView<'_>>,
    actions: &mut Vec<Action>,
) -> bool {
    let popup = Popup::new(
        open.place.with("modulation card"),
        ui.ctx().clone(),
        card.anchor,
        ui.layer_id(),
    )
    .open(true)
    .close_behavior(PopupCloseBehavior::IgnoreClicks)
    .align(RectAlign::TOP)
    .align_alternatives(&[
        RectAlign::RIGHT,
        RectAlign::LEFT,
        RectAlign::BOTTOM,
        RectAlign::RIGHT_END,
        RectAlign::LEFT_END,
    ])
    .gap(CARD_GAP);
    let shown = popup.show(|ui| {
        ui.set_width(CARD_WIDTH);
        card_body(ui, open, card, routes, kit, actions)
    });
    match shown {
        Some(shown) => {
            open.rect = shown.response.rect;
            shown.inner
        }
        None => true,
    }
}

/// Show the contents of the card. Give `false` when the card closes.
fn card_body(
    ui: &mut Ui,
    open: &mut Open,
    card: &Card<'_>,
    routes: &[CardRoute],
    kit: Option<&KitView<'_>>,
    actions: &mut Vec<Action>,
) -> bool {
    if routes.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for route in routes {
                let text = RichText::new(route.source.as_ref()).small();
                let button = egui::Button::selectable(route.id == open.route, text)
                    .stroke(egui::Stroke::new(1.0, route.color));
                if ui.add(button).hint("Show this modulation").clicked() {
                    open.route = route.id;
                }
            }
        });
    }
    let Some(route) = routes.iter().find(|r| r.id == open.route) else {
        return false;
    };
    ui.horizontal(|ui| {
        let (swatch, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().rect_filled(swatch, 2.0, route.color);
        // The gaps of the ring, for a source with the second mark.
        for n in 0..route.mark {
            let x = swatch.left() + swatch.width() * (n + 1) as f32 / (route.mark + 1) as f32;
            let gap = egui::Stroke::new(2.0, ui.visuals().window_fill);
            ui.painter().vline(x, swatch.y_range(), gap);
        }
        let title = RichText::new(format!("{} → {}", route.source, card.name)).strong();
        ui.add(egui::Label::new(title).truncate());
    });
    let amount = ui
        .horizontal(|ui| {
            ui.label("Depth");
            let mut amount = route.amount;
            // The slider takes the room between the label and the value cell.
            ui.spacing_mut().slider_width =
                (ui.available_width() - cell::box_width(ui, SIGNED_PERCENT_CHARS) - 8.0).max(60.0);
            let slider = cell::slider_cell(
                ui,
                &mut amount,
                -1.0..=1.0,
                &signed_percent(route.amount),
                SIGNED_PERCENT_CHARS,
            )
            .hint(
                "How far the source moves the knob: a part of the range of the knob. \
                 Negative values move the other way. Double-click: 0.",
            );
            if slider.double_clicked() {
                Some(0.0)
            } else {
                slider.changed().then_some(amount)
            }
        })
        .inner;
    if let Some(amount) = amount {
        route.push(Edit::Amount(amount), kit, actions);
        if let Some(last) = &mut open.depth {
            *last = ui.input(|i| i.time);
        }
    }
    let range = route.range_text(card.position, card.text_at);
    let range = RichText::new(format!("Range: {range}")).small();
    ui.add(egui::Label::new(range).truncate())
        .hint("The lowest and the highest value that this modulation gives");
    switches(ui, route, kit, actions);
    depth_hint(ui, open.depth.is_some(), card.is_control);
    let mut stays = true;
    ui.horizontal(|ui| {
        if card.is_control && edit_button(ui, route, kit, actions) {
            stays = false;
        }
        if ui
            .button("Remove")
            .hint("Remove this modulation from the knob")
            .clicked()
        {
            route.push(Edit::Remove, kit, actions);
            stays = false;
        }
    });
    stays
}

/// Show the polarity and the on switch of `route`.
fn switches(ui: &mut Ui, route: &CardRoute, kit: Option<&KitView<'_>>, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let mut both = route.both_sides;
        let switch = ui
            .add_enabled(
                route.bipolar.is_some(),
                egui::Checkbox::new(&mut both, "± Both directions"),
            )
            .hint(
                "On: the source moves the knob to both sides of its value. Off: only to the \
                 side of the depth",
            )
            .why("The source sets the direction");
        if switch.changed() {
            route.push(Edit::Bipolar(both), kit, actions);
        }
        let hint = match route.id {
            RouteId::Kit { .. } => "Turn the modulation off to hear the sound without it",
            RouteId::Chain(..) => {
                "Turn the modulator off or on: all its targets go back to their values and keep \
                 their depths. The power button of its box does the same"
            }
        };
        let mut on = route.on;
        if ui.checkbox(&mut on, "On").hint(hint).changed() {
            route.push(Edit::On(on), kit, actions);
        }
    });
}

/// Show what to do next, in a place of two lines: the card keeps its size
/// when the depth mode ends.
fn depth_hint(ui: &mut Ui, depth: bool, knob: bool) {
    if !knob {
        return;
    }
    let text = if depth {
        "Drag up or down on the control to set the depth. Click outside or press Esc when you \
         are done."
    } else {
        "The ring or the bar shows how far the control moves. Click it to open this card again."
    };
    let row = ui.text_style_height(&egui::TextStyle::Small);
    let size = vec2(ui.available_width(), row * 2.0 + 2.0);
    ui.allocate_ui(size, |ui| {
        ui.set_min_size(size);
        ui.label(RichText::new(text).small());
    });
}

/// Show the button that goes to the settings of the source of `route`, if it
/// has settings. Tell if the user clicked it.
fn edit_button(
    ui: &mut Ui,
    route: &CardRoute,
    kit: Option<&KitView<'_>>,
    actions: &mut Vec<Action>,
) -> bool {
    match (route.id, kit) {
        (RouteId::Kit { source, .. }, Some(view)) if !source_rail::has_editor(view, source) => {
            return false;
        }
        _ => {}
    }
    let clicked = ui
        .button(format!("Edit {}", route.source))
        .hint("Show the settings of the source: its speed and its shape")
        .clicked();
    if clicked {
        match (route.id, kit) {
            (RouteId::Kit { source, .. }, Some(view)) => {
                source_rail::open_editor(ui.ctx(), view, source, actions);
            }
            (RouteId::Chain(device, _), _) => {
                ui.data_mut(|d| d.insert_temp(device_id(), Some(device)));
            }
            (RouteId::Kit { .. }, None) => {}
        }
    }
    clicked
}

/// Give the ID of the request to show a modulator of the device chain.
fn device_id() -> Id {
    Id::unique("modulation card device")
}

/// Take the modulator that the user asked for with the edit button of a card
/// since the last call: the device panel selects it and scrolls to it.
pub fn take_device(ctx: &Context) -> Option<DeviceId> {
    ctx.data_mut(|d| d.remove_temp::<Option<DeviceId>>(device_id()))
        .flatten()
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Give a route of `source` with `color`.
    fn route(source: &'static str, color: Color32) -> CardRoute {
        CardRoute {
            id: RouteId::Kit {
                owner: ModOwner::Track(sounder_engine::TrackId(1)),
                index: 0,
                source: Source::Lfo(0),
            },
            source: Cow::Borrowed(source),
            color,
            mark: 0,
            amount: 0.5,
            both_sides: true,
            bipolar: None,
            on: true,
            now: None,
        }
    }

    #[test]
    fn the_tooltip_lists_the_routes() {
        let route = route("LFO 1", Color32::WHITE);
        let off = CardRoute {
            amount: -0.25,
            on: false,
            ..route.clone()
        };
        let one = CardRoute {
            both_sides: false,
            ..route.clone()
        };
        let text_at = |position: f32| format!("{:.0}", position * 100.0);
        assert_eq!(tooltip(&[], 0.4, &text_at), "");
        let text = tooltip(&[route, one, off], 0.4, &text_at);
        let lines = "LFO 1 +50 %: 0 to 90\nLFO 1 +50 %: 40 to 90\nLFO 1 -25 %: off\n";
        assert!(text.starts_with(lines), "{text}");
    }

    /// RP-10: sources with one color have different marks, one source has one mark.
    #[test]
    fn sources_of_one_color_have_different_marks() {
        let (white, red) = (Color32::WHITE, Color32::RED);
        let mut routes = [
            route("LFO 1", white),
            route("Env 1", red),
            route("LFO 5", red),
            route("LFO 1", white),
            route("LFO 1 (chain)", red),
            route("LFO 5", red),
        ];
        set_marks(&mut routes);
        assert_eq!(routes.map(|r| r.mark), [0, 0, 1, 0, 2, 1]);
        assert_eq!(chain_name("LFO 1".into(), true), "LFO 1 (chain)");
        assert_eq!(chain_name("LFO 1".into(), false), "LFO 1");
    }

    #[test]
    fn a_mark_cuts_the_ring_into_parts_inside_its_range() {
        assert_eq!(ring_parts((0.25, 0.75), 0), [(0.25, 0.5)]);
        let counts = [1, 2].map(|mark| {
            let parts = ring_parts((0.25, 0.75), mark);
            assert_eq!(parts[0].0, 0.25);
            for (start, length) in &parts {
                assert!(*length > 0.0 && start + length <= 0.75 + 1e-6, "{parts:?}");
            }
            parts.len()
        });
        assert!(counts[0] > 1 && counts[1] > counts[0], "{counts:?}");
        assert_eq!(ring_parts((0.5, 0.5), 1).len(), 1, "a depth of 0");
    }
}
