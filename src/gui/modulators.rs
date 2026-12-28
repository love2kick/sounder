//! The modulator part of a device box: the output, the map mode and the targets.
//!
//! A modulator box shows its knobs and, to the right, a bar with the output
//! of the modulator, a "Map" button and the list of its targets. "Map" starts
//! the map mode: the knobs of the channel that the modulator can move get a halo,
//! a banner in the title row of the device panel tells what to do, and a click on
//! a knob makes it a target. "+ Target" lists the parameters of the channel by
//! device, with a search field.
//!
//! Each target has its name, a button with its depth, which opens the modulation
//! card ([`super::mod_card`]), and a remove button. The knob of the row under the
//! pointer shows a halo, and a click on the name goes to the knob (see
//! [`super::knob_link`]). The knobs that a modulator moves show a ring in the
//! color of the modulator (see [`super::mod_colors`]).

use eframe::egui::{self, Align2, Button, Color32, Rect, RichText, Ui};
use sounder_engine::DeviceId;
use sounder_model::{AutomationTarget, ChannelTarget, DeviceModel, ModulationTarget};
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};

use super::actions::{Action, ModulationAction};
use super::knob_routes::CardRoute;
use super::mod_card;
use super::theme::Palette;
use super::{knob_link, menus, mod_colors};
use crate::controller::{Controller, is_bipolar};
use crate::gui::info::Hint;

/// The width of the modulator part in points.
const WIDTH: f32 = 230.0;

/// The width of the "+ Target" menu in points.
const MENU_WIDTH: f32 = 230.0;

/// The height of the list in the "+ Target" menu in points. It does not change
/// with the search: the menu keeps its place.
const MENU_HEIGHT: f32 = 300.0;

/// The most targets of a group that is open at the start in the "+ Target" menu.
const OPEN_GROUP: usize = 12;

/// Show the output, the map button and the targets of a modulator.
pub fn show(ui: &mut Ui, controller: &Controller, device: &DeviceModel, actions: &mut Vec<Action>) {
    let id = device.id;
    let mapping = controller.modulation_mapping() == Some(id);
    if !device.bypass && !controller.settings().playing {
        // The output moves also while the transport stops. While it plays,
        // the window draws at the play frame rate anyway. A moving output
        // draws 15 frames a second, a still one is read 4 times a second.
        let output = controller.modulator_output(id).unwrap_or(0.0);
        let key = egui::Id::unique(("modulator-output", id));
        let moved = ui.ctx().data_mut(|data| {
            let before = data.get_temp::<f32>(key);
            data.insert_temp(key, output);
            before.is_none_or(|before| (before - output).abs() > 1e-4)
        });
        let wait = if moved { 66 } else { 250 };
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(wait));
    }
    ui.vertical(|ui| {
        ui.set_width(WIDTH);
        ui.horizontal(|ui| {
            let output = controller.modulator_output(id).unwrap_or(0.0);
            let color = mod_colors::chain(ui.visuals(), controller, id);
            let output = (!device.bypass).then_some(output);
            output_bar(ui, output, is_bipolar(device), color);
            // The text stays "Map": the button keeps its size, the banner tells the state.
            if ui
                .add(Button::new("Map").selected(mapping))
                .hint(if mapping {
                    "Click a knob of this track to move it with the modulator. \
                     Click here or press Esc to stop."
                } else {
                    "Click, then click a knob of this track: the modulator moves it."
                })
                .clicked()
            {
                actions.push(ModulationAction::MapMode((!mapping).then_some(id)).into());
            }
        });
        if device.modulation.is_empty() {
            ui.weak("No targets. Click Map, then a knob, or add a target below.");
        }
        for route in &device.modulation {
            target_row(ui, controller, device, route, actions);
        }
        target_menu(ui, controller, id, actions);
    });
}

/// Show the "+ Target" button and its menu: the parameters that the modulator
/// `id` can move, in a group for each device, and a search field. Enter adds the
/// first parameter that the search finds.
fn target_menu(ui: &mut Ui, controller: &Controller, id: DeviceId, actions: &mut Vec<Action>) {
    let button = ui
        .button("+ Target")
        .hint("Add a parameter of this channel as a target");
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(MENU_WIDTH);
            let search = menus::filter_field(ui);
            let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
            let mut groups = controller.modulation_groups(id);
            for group in &mut groups {
                let name = group.name.to_lowercase();
                group.params.retain(|param| {
                    let target = param.name.to_lowercase();
                    let mut words = words.iter();
                    words.all(|word| name.contains(word) || target.contains(word))
                });
            }
            groups.retain(|group| !group.params.is_empty());
            let enter = !words.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut chosen = groups
                .first()
                .filter(|_| enter)
                .map(|group| group.params[0].target);
            egui::ScrollArea::vertical()
                .max_height(MENU_HEIGHT)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if groups.is_empty() {
                        ui.label("No parameter has this name.");
                    }
                    for (n, group) in groups.iter().enumerate() {
                        // The search opens all groups and does not change the
                        // groups that the user opened: they have their own ID.
                        let searches = !words.is_empty();
                        egui::CollapsingHeader::new(&group.name)
                            .id_salt((n, &group.name, searches))
                            .default_open(searches || group.params.len() <= OPEN_GROUP)
                            .show(ui, |ui| {
                                for param in &group.params {
                                    let item = ui.add(Button::new(&*param.name).frame(false));
                                    if item.hovered() {
                                        point(ui, controller, id, param.target);
                                    }
                                    if item.clicked() {
                                        chosen = Some(param.target);
                                    }
                                }
                            });
                    }
                });
            if let Some(target) = chosen {
                let channel = controller.project().device_channel(id);
                let channel = channel.unwrap_or(ChannelTarget::Master);
                let amount = controller.start_amount(channel, target);
                actions.push(ModulationAction::Amount(id, target, Some(amount)).into());
                ui.close();
            }
        });
}

/// Light the knob of `target` of the modulator `id` (see [`knob_link::point`]).
fn point(ui: &Ui, controller: &Controller, id: DeviceId, target: AutomationTarget) {
    if let Some(channel) = controller.project().device_channel(id) {
        let color = mod_colors::chain(ui.visuals(), controller, id);
        knob_link::point(ui.ctx(), channel, target, color);
    }
}

/// Go to the control of `target` of the modulator `id` (see [`knob_link::open`]).
fn go(
    ui: &Ui,
    controller: &Controller,
    id: DeviceId,
    target: AutomationTarget,
    actions: &mut Vec<Action>,
) {
    if let Some(channel) = controller.project().device_channel(id) {
        let color = mod_colors::chain(ui.visuals(), controller, id);
        knob_link::open(ui.ctx(), controller, (channel, target), color, actions);
    }
}

/// Show the row of one target: its name, a button with the depth that opens
/// the modulation card, and a remove button.
fn target_row(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    route: &ModulationTarget,
    actions: &mut Vec<Action>,
) {
    let id = device.id;
    let place = egui::Id::unique(("modulator target", id, route.target));
    let channel = controller.project().device_channel(id);
    let channel = channel.unwrap_or(ChannelTarget::Master);
    let found = controller.target_info(channel, route.target);
    let exists = found.is_some();
    let scale = found.as_ref().map(|info| info.scale);
    let name = found.map_or_else(
        || {
            let label = controller.target_label(channel, route.target);
            format!("{} (gone)", label.name())
        },
        |info| info.name(),
    );
    let row = ui.vertical(|ui| {
        let text = RichText::new(&name).small();
        let link = ui
            .add_enabled(exists, Button::new(text).frame(false).truncate())
            .hint_with(|| format!("{name}: click to show the knob"))
            .why("The device of this target is gone. Remove the target.");
        if link.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if link.clicked() {
            go(ui, controller, id, route.target, actions);
        }
        ui.horizontal(|ui| {
            let amount = signed_percent(route.amount);
            let text = RichText::new(format!("Depth {amount:>SIGNED_PERCENT_CHARS$}")).monospace();
            let button = ui
                .add(Button::new(text))
                .hint_with(|| format!("Change the depth of the modulation of {name}"));
            let view = controller.modulation_view(device, route);
            let source = controller.device_label(id);
            let card = CardRoute::of_chain(ui, controller, &view, source.into());
            let value = scale.and_then(|scale| {
                Some((scale, controller.value_on(channel, route.target, scale)?))
            });
            mod_card::row_card(ui, place, (button.rect, &name), value, &card, actions);
            if button.clicked() {
                mod_card::open(ui.ctx(), place, card.id, false);
            }
            if ui
                .add(Button::new("✕").frame(false))
                .hint_with(|| format!("Remove the target {name}"))
                .clicked()
            {
                actions.push(ModulationAction::Amount(id, route.target, None).into());
            }
        });
    });
    if exists && ui.rect_contains_pointer(row.response.rect) {
        point(ui, controller, id, route.target);
    }
}

/// Paint the output of a modulator as a bar: from the middle for a bipolar
/// output (-1 to 1), from the left for an output from 0 to 1. A modulator that is off
/// (`None`) has no bar, but the text `Off`.
fn output_bar(ui: &mut Ui, output: Option<f32>, bipolar: bool, color: Color32) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(90.0, 12.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let Some(output) = output else {
        let font = egui::TextStyle::Small.resolve(ui.style());
        let color = Palette::of_ui(ui).hint;
        painter.text(rect.center(), Align2::CENTER_CENTER, "Off", font, color);
        response.hint("The modulator is off: its targets have their values and keep their depths");
        return;
    };
    let x = |value: f32| rect.left() + rect.width() * value.clamp(0.0, 1.0);
    let (from, to) = if bipolar {
        (0.5, 0.5 + 0.5 * output)
    } else {
        (0.0, output)
    };
    let (low, high) = if from < to { (from, to) } else { (to, from) };
    painter.rect_filled(
        Rect::from_x_y_ranges(x(low)..=x(high).max(x(low) + 1.0), rect.y_range()),
        2.0,
        color,
    );
    response.hint(if bipolar {
        "The output of the modulator, from -1 (left) to 1 (right)"
    } else {
        "The output of the modulator, from 0 (left) to 1 (right)"
    });
}
