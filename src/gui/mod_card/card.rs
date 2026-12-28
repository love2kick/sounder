//! The modulation card: its place next to the control and its contents.

use eframe::egui::{
    self, Context, Id, Popup, PopupCloseBehavior, Rect, RectAlign, RichText, Ui, vec2,
};
use sounder_engine::DeviceId;
use sounder_ui::cell;
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};

use super::closes;
use super::state::{Open, keep, state};
use crate::controller::ValueScale;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::knob_routes::{CardRoute, Edit, RouteId};
use crate::gui::mod_kit::KitView;
use crate::gui::source_rail;

/// The width of the contents of the card in points.
const CARD_WIDTH: f32 = 236.0;

/// The space between the knob and the card in points.
const CARD_GAP: f32 = 6.0;

/// What a card tells about its control.
pub(super) struct Card<'a> {
    /// The place of the control: the card is next to it.
    pub(super) anchor: Rect,
    /// The name of the parameter.
    pub(super) name: &'a str,
    /// The position of the control from 0 to 1.
    pub(super) position: f32,
    /// The value text at a position.
    pub(super) text_at: &'a dyn Fn(f32) -> String,
    /// Tells if the control is a knob or a list. A row of a modulator box is not one.
    pub(super) is_control: bool,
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
pub(super) fn show_card(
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
        route_buttons(ui, open, routes);
    }
    let Some(route) = routes.iter().find(|r| r.id == open.route) else {
        return false;
    };
    title(ui, route, card.name);
    if let Some(amount) = depth_slider(ui, route.amount) {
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
    let row = ui.horizontal(|ui| {
        let edits = card.is_control && edit_button(ui, route, kit, actions);
        let removes = ui
            .button("Remove")
            .hint("Remove this modulation from the knob")
            .clicked();
        if removes {
            route.push(Edit::Remove, kit, actions);
        }
        edits || removes
    });
    !row.inner
}

/// Show a button for each source of the knob: a click shows its route.
fn route_buttons(ui: &mut Ui, open: &mut Open, routes: &[CardRoute]) {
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

/// Show the mark of the source of `route` and `LFO 1 → Cutoff` for the control `name`.
fn title(ui: &mut Ui, route: &CardRoute, name: &str) {
    ui.horizontal(|ui| {
        let (swatch, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().rect_filled(swatch, 2.0, route.color);
        // The gaps of the ring, for a source with the second mark.
        for n in 0..route.mark {
            let x = swatch.left() + swatch.width() * (n + 1) as f32 / (route.mark + 1) as f32;
            let gap = egui::Stroke::new(2.0, ui.visuals().window_fill);
            ui.painter().vline(x, swatch.y_range(), gap);
        }
        let title = RichText::new(format!("{} → {name}", route.source)).strong();
        ui.add(egui::Label::new(title).truncate());
    });
}

/// Show the slider of the depth `amount`. Give the new depth after a change.
fn depth_slider(ui: &mut Ui, amount: f32) -> Option<f32> {
    let row = ui.horizontal(|ui| {
        ui.label("Depth");
        let mut new = amount;
        // The slider takes the room between the label and the value cell.
        ui.spacing_mut().slider_width =
            (ui.available_width() - cell::box_width(ui, SIGNED_PERCENT_CHARS) - 8.0).max(60.0);
        let slider = cell::slider_cell(
            ui,
            &mut new,
            -1.0..=1.0,
            &signed_percent(amount),
            SIGNED_PERCENT_CHARS,
        )
        .hint(
            "How far the source moves the knob: a part of the range of the knob. \
             Negative values move the other way. Double-click: 0.",
        );
        if slider.double_clicked() {
            Some(0.0)
        } else {
            slider.changed().then_some(new)
        }
    });
    row.inner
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
