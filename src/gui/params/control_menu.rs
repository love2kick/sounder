//! The right-click menu of a control.

use eframe::egui::{Button, Id, RichText, Stroke, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::DeviceId;
use sounder_model::{MacroTarget, RackOwner};

use super::learn::learned_cc;
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, MidiAction, ModulationAction, RackAction};
use crate::gui::info::Hint;
use crate::gui::{automation_chooser, knob_routes, mod_card, mod_colors, mod_steps};

/// The control whose menu shows.
pub(super) struct Subject<'a> {
    pub controller: &'a Controller,
    pub id: Id,
    pub info: &'a ParamInfo,
    /// The MIDI learn target, or `None` for a parameter that cannot be learned.
    pub learn: Option<LearnTarget>,
}

/// Show the menu item that opens the card of a control with `routes`.
pub(super) fn card_item(ui: &mut Ui, id: Id, info: &ParamInfo, routes: &[knob_routes::CardRoute]) {
    if let Some(newest) = routes.last()
        && ui
            .button("Modulation…")
            .hint_with(|| {
                let word = mod_steps::word(info);
                format!("Show the card with the depth of each modulation of this {word}")
            })
            .clicked()
    {
        mod_card::open(ui.ctx(), id, newest.id, false);
        ui.close();
    }
}

/// Show the menu items that move a control with a modulator of the device
/// chain: "Modulate with" lists the modulators of the channel, and "New LFO on
/// this knob" adds one. Both open the depth mode of the control, like a drop.
fn modulation_items(ui: &mut Ui, subject: &Subject<'_>, actions: &mut Vec<Action>) {
    let controller = subject.controller;
    let found = match subject.learn {
        Some(learn) => controller
            .modulation_target(learn)
            .map(|(channel, target)| (learn, channel, target)),
        None => Err(
            "The modulators of the track do not reach an instrument in a rack chain. Map the \
             knob to a macro of the rack, then modulate the macro."
                .to_owned(),
        ),
    };
    let modulators: Vec<DeviceId> = found.as_ref().map_or_else(
        |_| Vec::new(),
        |(_, channel, _)| controller.modulators(*channel).collect(),
    );
    if let Ok((learn, channel, target)) = found
        && !modulators.is_empty()
    {
        ui.menu_button("Modulate with", |ui| {
            let routes = controller.modulations_on(learn);
            for device in modulators {
                let moves = routes.iter().any(|route| route.source == device);
                if modulator_item(ui, subject, device, moves) {
                    if !moves {
                        let amount = controller.start_amount(channel, target);
                        actions.push(ModulationAction::Amount(device, target, Some(amount)).into());
                    }
                    let route = knob_routes::RouteId::Chain(device, target);
                    mod_card::open(ui.ctx(), subject.id, route, true);
                    ui.close();
                }
            }
        })
        .response
        .hint("The modulators in the device chain of this track");
    }
    let new = Button::new(mod_steps::new_lfo_text(subject.info));
    let new = ui.add_enabled(found.is_ok(), new);
    let clicked = new.clicked();
    let new = new.hint(
        "Add an LFO to the device chain that moves this control, then drag it up or down to set \
         the depth",
    );
    match found {
        Ok((learn, _, target)) if clicked => {
            // The action of this frame makes the device with this ID.
            let device = controller.project().next_device_id();
            actions.push(ModulationAction::AddLfoOn(learn).into());
            let route = knob_routes::RouteId::Chain(device, target);
            mod_card::open(ui.ctx(), subject.id, route, true);
            ui.close();
        }
        Ok(_) => {}
        Err(reason) => {
            new.why(reason);
        }
    }
}

/// Show the item of a modulator. `moves` tells if it moves the control now. Give `true` after a
/// click.
fn modulator_item(ui: &mut Ui, subject: &Subject<'_>, device: DeviceId, moves: bool) -> bool {
    let controller = subject.controller;
    let color = mod_colors::chain(ui.visuals(), controller, device);
    let item =
        Button::selectable(moves, controller.device_label(device)).stroke(Stroke::new(1.0, color));
    let hint = if moves {
        "The modulator moves this control: show its depth"
    } else {
        "Move this control with the modulator, then drag it up or down to set the depth"
    };
    ui.add(item).hint(hint).clicked()
}

/// Show the right-click menu of a control: type a value, reset, the modulators
/// of the chain, automation, MIDI learn.
pub(super) fn control_menu(
    ui: &mut Ui,
    subject: &Subject<'_>,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) {
    let (controller, info) = (subject.controller, subject.info);
    ui.label(RichText::new(info.name).strong());
    if info.steps.is_empty() && ui.button("Type a value…").clicked() {
        ui.data_mut(|d| d.insert_temp(subject.id.with("text"), String::new()));
        ui.close();
    }
    if ui
        .button(format!("Default value ({})", info.format(info.default)))
        .clicked()
    {
        actions.push(action(info.default));
        ui.close();
    }
    ui.separator();
    modulation_items(ui, subject, actions);
    ui.separator();
    automation_chooser::menu_item(ui, controller, subject.learn, actions);
    if let Some(learn) = subject.learn {
        midi_items(ui, controller, learn, actions);
        key_items(ui, controller, learn, actions);
    }
}

/// Show the MIDI items of a target: learn a controller, and remove the connection.
fn midi_items(ui: &mut Ui, controller: &Controller, learn: LearnTarget, actions: &mut Vec<Action>) {
    if controller.learn_waiting() == Some(learn) {
        if ui.button("Cancel MIDI learn").clicked() {
            actions.push(MidiAction::CancelLearn.into());
            ui.close();
        }
    } else if ui
        .button("MIDI learn")
        .hint("Then move a controller on your MIDI device")
        .clicked()
    {
        actions.push(MidiAction::Learn(learn).into());
        ui.close();
    }
    if let Some(cc) = learned_cc(controller, learn)
        && ui
            .button(format!("Remove MIDI connection (CC {cc})"))
            .clicked()
    {
        actions.push(MidiAction::ForgetLearn(learn).into());
        ui.close();
    }
}

/// Show the key mapping items of a target: map a computer key, and remove the mapping.
pub fn key_items(
    ui: &mut Ui,
    controller: &Controller,
    target: LearnTarget,
    actions: &mut Vec<Action>,
) {
    if controller.key_learn_waiting() == Some(target) {
        if ui.button("Cancel key mapping").clicked() {
            actions.push(MidiAction::CancelLearn.into());
            ui.close();
        }
    } else if ui
        .button("Map computer key")
        .hint("Then press a key. The key works when no text field has the focus.")
        .clicked()
    {
        actions.push(MidiAction::LearnKey(target).into());
        ui.close();
    }
    if let Some(key) = controller.mapped_key(target)
        && ui.button(format!("Remove key mapping ({key})")).clicked()
    {
        actions.push(MidiAction::ForgetKey(target).into());
        ui.close();
    }
}

/// Show the "Map to macro" submenu of a parameter in a rack.
pub(super) fn macro_menu(
    ui: &mut Ui,
    controller: &Controller,
    owner: RackOwner,
    target: MacroTarget,
    actions: &mut Vec<Action>,
) {
    let Some(rack) = controller.project().rack(owner) else {
        return;
    };
    ui.separator();
    ui.menu_button("Map to macro", |ui| {
        for index in 0..sounder_model::rack::MACROS {
            let mapped = rack
                .maps
                .iter()
                .any(|map| map.index == index && map.target == target);
            if ui
                .selectable_label(mapped, rack.macro_name(index))
                .clicked()
            {
                actions.push(RackAction::MapMacro(owner, index, target).into());
                ui.close();
            }
        }
    });
    if let Some(map) = rack.maps.iter().position(|map| map.target == target)
        && ui.button("Remove macro mapping").clicked()
    {
        actions.push(RackAction::UnmapMacro(owner, map).into());
        ui.close();
    }
}
