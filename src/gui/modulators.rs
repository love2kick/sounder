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

use eframe::egui::{self, Button, Color32, Rect, RichText, Ui};
use sounder_engine::DeviceId;
use sounder_model::rack::find_device;
use sounder_model::{AutomationTarget, ChannelTarget, CollapsedBox, DeviceModel, ModulationTarget};
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};

use super::actions::Action;
use super::mod_card::{self, CardRoute, RouteId};
use super::{knob_link, menus, mod_colors};
use crate::controller::{Controller, MAP_AMOUNT, is_bipolar};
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
                actions.push(Action::ModulationMap((!mapping).then_some(id)));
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
                actions.push(Action::Modulation(id, target, Some(MAP_AMOUNT)));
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

/// Go to the control of `target` of the modulator `id`: open its boxes, or the
/// mixer for the volume, the pan and a send (see [`knob_link::go`]).
fn go(
    ui: &Ui,
    controller: &Controller,
    id: DeviceId,
    target: AutomationTarget,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let Some(channel) = project.device_channel(id) else {
        return;
    };
    let devices = project.devices(channel).unwrap_or_default();
    let mut boxes = Vec::new();
    match target {
        AutomationTarget::Device(device, _) => {
            // The device, the racks around it, or the instrument with its rack.
            let outer = devices
                .iter()
                .find(|d| find_device(std::slice::from_ref(d), device).is_some());
            match (outer, channel) {
                (Some(outer), _) => boxes.push(CollapsedBox::Device(outer.id)),
                (None, ChannelTarget::Track(track)) => {
                    boxes.push(CollapsedBox::Instrument(track));
                }
                _ => {}
            }
            boxes.push(CollapsedBox::Device(device));
        }
        AutomationTarget::Instrument(_) => {
            if let ChannelTarget::Track(track) = channel {
                boxes.push(CollapsedBox::Instrument(track));
            }
        }
        _ => actions.push(Action::OpenTab(crate::settings::ViewTab::Mixer)),
    }
    for key in boxes {
        if controller.is_collapsed(key) {
            actions.push(Action::SetCollapsed(key, false));
        }
    }
    let color = mod_colors::chain(ui.visuals(), controller, id);
    knob_link::go(ui.ctx(), channel, target, color);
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
    let found = controller.modulation_target_name(id, route.target);
    let exists = found.is_some();
    let name = found.unwrap_or_else(|| format!("{} (gone)", route.target));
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
            let output = controller.modulator_output(id).unwrap_or(0.0);
            let card = CardRoute {
                id: RouteId::Chain(id, route.target),
                source: controller.device_label(id).into(),
                color: mod_colors::chain(ui.visuals(), controller, id),
                amount: route.amount,
                both_sides: is_bipolar(device),
                bipolar: None,
                on: None,
                now: Some(route.amount * output),
            };
            mod_card::row_card(ui, place, (button.rect, &name), &card, actions);
            if button.clicked() {
                mod_card::open(ui.ctx(), place, card.id, false);
            }
            if ui
                .add(Button::new("✕").frame(false))
                .hint_with(|| format!("Remove the target {name}"))
                .clicked()
            {
                actions.push(Action::Modulation(id, route.target, None));
            }
        });
    });
    if exists && ui.rect_contains_pointer(row.response.rect) {
        point(ui, controller, id, route.target);
    }
}

/// Paint the output of a modulator as a bar: from the middle for a bipolar
/// output (-1 to 1), from the left for an output from 0 to 1.
fn output_bar(ui: &mut Ui, output: f32, bipolar: bool, color: Color32) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(90.0, 12.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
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
