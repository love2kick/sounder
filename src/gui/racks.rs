//! The chains of a rack in the device panel, and the chain of a drum pad.
//!
//! A rack box shows its macros and its chain selector (the knobs), then the
//! chain list, the macro mappings and the devices of the selected chain.

use eframe::egui::{self, Button, CollapsingHeader, DragValue, Grid, Id, RichText, Ui};
use sounder_dsp::{ParamInfo, Unit};
use sounder_engine::{DeviceKind, instrument_params};
use sounder_model::{
    AutomationTarget, ChainRef, DeviceModel, InstrumentKind, MacroMap, MacroTarget, Project,
    RackModel, RackOwner, Zone,
};

use sounder_ui::snap;

use super::actions::{
    Action, DeviceAction, DialogAction, InstrumentAction, RackAction, ShowAction,
};
use super::mod_kit::KitView;
use super::params::{self, DevicePage, MacroSource, ParamTarget, ParamView};
use super::{layouts, menus};
use crate::controller::mods::ModOwner;
use crate::controller::{ChainChange, Controller, LearnTarget, Place};
use crate::gui::info::Hint;

/// Show the chains of a rack under the rack knobs. `midi` tells if the rack is a MIDI rack.
/// `favorites` are the favourite browser items of the settings, for the presets of a patch.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    owner: RackOwner,
    rack: &RackModel,
    midi: bool,
    favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let selected_id = Id::unique(("rack chain", owner));
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(selected_id))
        .unwrap_or(0)
        .min(rack.chains.len().saturating_sub(1));
    if let Some((_, AutomationTarget::Device(id, _))) = super::knob_link::wanted(ui.ctx())
        && let Some(chain) = rack.chains.iter().position(|c| {
            sounder_model::rack::find_device(&c.devices, id).is_some()
                || c.instrument.as_ref().is_some_and(|i| i.id == Some(id))
        })
    {
        selected = chain;
    }
    let notes = midi || matches!(owner, RackOwner::Instrument(_));
    chain_list(ui, owner, rack, notes, &mut selected, actions);
    ui.data_mut(|d| d.insert_temp(selected_id, selected));
    if !rack.maps.is_empty() {
        mappings(ui, controller, owner, rack, actions);
    }
    macro_names(ui, owner, rack, actions);
    let Some(chain) = rack.chains.get(selected) else {
        ui.weak("The rack has no chains. Click \"+ Chain\".");
        return;
    };
    ui.separator();
    ui.label(RichText::new(format!("Chain: {}", chain.name)).strong());
    let chain_ref = Project::rack_chain(owner, selected);
    ui.horizontal_top(|ui| {
        if let RackOwner::Instrument(track) = owner {
            chain_instrument(
                ui,
                controller,
                (track, rack),
                selected,
                chain.instrument.as_ref(),
                favorites,
                actions,
            );
        }
        chain_devices(ui, controller, chain_ref, &chain.devices, midi, actions);
    });
}

/// Show the list of chains with their settings, and the "+ Chain" button.
fn chain_list(
    ui: &mut Ui,
    owner: RackOwner,
    rack: &RackModel,
    notes: bool,
    selected: &mut usize,
    actions: &mut Vec<Action>,
) {
    Grid::new(("rack chains", owner))
        .striped(true)
        .spacing([6.0, 2.0])
        .show(ui, |ui| {
            ui.weak("Chain");
            ui.weak("");
            ui.weak("Volume");
            ui.weak("Pan");
            if notes {
                ui.weak("Keys");
                ui.weak("Velocity");
            }
            ui.weak("Select");
            ui.weak("");
            ui.end_row();
            for (index, chain) in rack.chains.iter().enumerate() {
                let change = |change| Action::Rack(RackAction::ChangeChain(owner, index, change));
                let name = ui
                    .selectable_label(*selected == index, &chain.name)
                    .hint("Click to show the devices of the chain. Right-click to rename it.");
                if name.clicked() {
                    *selected = index;
                }
                name.context_menu(|ui| {
                    let id = Id::unique(("chain name", owner, index));
                    let mut text = ui
                        .data(|d| d.get_temp::<String>(id))
                        .unwrap_or_else(|| chain.name.clone());
                    let field = ui.text_edit_singleline(&mut text);
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Rename").clicked() || enter {
                        actions.push(change(ChainChange::Name(text.clone())));
                        ui.data_mut(|d| d.remove::<String>(id));
                        ui.close();
                    } else {
                        ui.data_mut(|d| d.insert_temp(id, text));
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add(Button::new("M").small().selected(chain.mute))
                        .hint("Mute the chain")
                        .clicked()
                    {
                        actions.push(change(ChainChange::Mute(!chain.mute)));
                    }
                    if ui
                        .add(Button::new("S").small().selected(chain.solo))
                        .hint("Solo: only the soloed chains play")
                        .clicked()
                    {
                        actions.push(change(ChainChange::Solo(!chain.solo)));
                    }
                });
                let mut volume = chain.volume_db;
                let drag = DragValue::new(&mut volume)
                    .range(-70.0..=6.0)
                    .speed(0.2)
                    .fixed_decimals(1)
                    .suffix(" dB");
                // `-70.0 dB`.
                if sounder_ui::cell::drag_box(ui, drag, 8).changed() {
                    actions.push(change(ChainChange::Volume(volume)));
                }
                let mut pan = chain.pan;
                let drag = DragValue::new(&mut pan)
                    .range(-1.0..=1.0)
                    .speed(0.01)
                    .fixed_decimals(2);
                // `-1.00`.
                if sounder_ui::cell::drag_box(ui, drag, 5)
                    .hint("Pan: -1 is left, 1 is right")
                    .changed()
                {
                    actions.push(change(ChainChange::Pan(pan)));
                }
                if notes {
                    if let Some(zone) = zone_edit(ui, chain.keys, true) {
                        actions.push(change(ChainChange::Keys(zone)));
                    }
                    if let Some(zone) = zone_edit(ui, chain.velocities, false) {
                        actions.push(change(ChainChange::Velocities(zone)));
                    }
                }
                if let Some(zone) = zone_edit(ui, chain.selector, false) {
                    actions.push(change(ChainChange::Selector(zone)));
                }
                if ui
                    .add(Button::new("✕").frame(false))
                    .hint("Remove the chain and its devices")
                    .clicked()
                {
                    actions.push(RackAction::RemoveChain(owner, index).into());
                }
                ui.end_row();
            }
        });
    if rack.chains.len() < sounder_model::rack::MAX_CHAINS
        && ui
            .button("+ Chain")
            .hint("Add a chain: all chains get the same input")
            .clicked()
    {
        actions.push(RackAction::AddChain(owner).into());
        *selected = rack.chains.len();
    }
}

/// Show the two ends of a zone. `notes` shows note names. Give the new zone after a change.
fn zone_edit(ui: &mut Ui, zone: Zone, notes: bool) -> Option<Zone> {
    let mut low = zone.low;
    let mut high = zone.high;
    let mut changed = false;
    ui.horizontal(|ui| {
        let format = move |value: f64, _| {
            if notes {
                sounder_dsp::param::note_name(value as u8)
            } else {
                format!("{value:.0}")
            }
        };
        changed |= ui
            .add(
                DragValue::new(&mut low)
                    .range(0..=127)
                    .custom_formatter(format),
            )
            .changed();
        ui.label("–");
        changed |= ui
            .add(
                DragValue::new(&mut high)
                    .range(0..=127)
                    .custom_formatter(format),
            )
            .changed();
    });
    changed.then_some(Zone { low, high })
}

/// Show the macro mappings with their ranges.
fn mappings(
    ui: &mut Ui,
    controller: &Controller,
    owner: RackOwner,
    rack: &RackModel,
    actions: &mut Vec<Action>,
) {
    CollapsingHeader::new(format!("Macro mappings ({})", rack.maps.len()))
        .id_salt(("macro mappings", owner))
        .show(ui, |ui| {
            Grid::new(("macro map grid", owner))
                .spacing([6.0, 2.0])
                .show(ui, |ui| {
                    for (index, map) in rack.maps.iter().enumerate() {
                        ui.label(rack.macro_name(map.index));
                        ui.label(format!("→ {}", target_name(controller, rack, map)));
                        let mut min = map.min;
                        let mut max = map.max;
                        let changed = ui
                            .add(DragValue::new(&mut min).speed(0.01).prefix("min "))
                            .changed()
                            | ui.add(DragValue::new(&mut max).speed(0.01).prefix("max "))
                                .changed();
                        if changed {
                            actions.push(RackAction::MacroRange(owner, index, min, max).into());
                        }
                        if ui
                            .add(Button::new("✕").frame(false))
                            .hint("Remove the mapping")
                            .clicked()
                        {
                            actions.push(RackAction::UnmapMacro(owner, index).into());
                        }
                        ui.end_row();
                    }
                });
            ui.weak("Right-click a knob in a chain to map it to a macro.");
        });
}

/// Give the name for people of the parameter of a macro mapping.
fn target_name(controller: &Controller, rack: &RackModel, map: &MacroMap) -> String {
    match map.target {
        MacroTarget::Device(id, param) => match controller.project().device(id) {
            Some(device) => {
                let name = sounder_engine::model_params(device)
                    .get(param)
                    .map_or("?", |info| info.name);
                format!("{} {name}", controller.device_label(id))
            }
            None => "Removed device".to_owned(),
        },
        MacroTarget::ChainInstrument(chain, param) => {
            let instrument = rack.chains.get(chain).and_then(|c| c.instrument.as_ref());
            let name = match instrument.and_then(|i| i.patch.as_deref()) {
                Some(patch) => patch.knob_name(param),
                None => instrument
                    .and_then(|i| instrument_params(i.kind).get(param))
                    .map_or("?", |info| info.name)
                    .to_owned(),
            };
            let chain = rack.chains.get(chain).map_or("?", |c| c.name.as_str());
            format!("{chain} {name}")
        }
    }
}

/// Show the instrument of a chain of an instrument rack, with its knobs.
fn chain_instrument(
    ui: &mut Ui,
    controller: &Controller,
    (track, rack): (sounder_engine::TrackId, &RackModel),
    chain: usize,
    instrument: Option<&sounder_model::ChainInstrument>,
    favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let name = instrument.map_or_else(|| "No instrument".to_owned(), |i| i.name());
                ui.label(RichText::new(name).strong());
                ui.menu_button("Instrument", |ui| {
                    for kind in InstrumentKind::CHAIN {
                        if ui.button(crate::browser::instrument_name(kind)).clicked() {
                            actions
                                .push(RackAction::ChainInstrument(track, chain, Some(kind)).into());
                            ui.close();
                        }
                    }
                    if instrument.is_some() && ui.button("No instrument").clicked() {
                        actions.push(RackAction::ChainInstrument(track, chain, None).into());
                        ui.close();
                    }
                    ui.separator();
                    super::devices::plugin_menu(
                        ui,
                        controller,
                        true,
                        "",
                        |id| Action::Rack(RackAction::ChainPlugin(track, chain, id)),
                        actions,
                    );
                });
                if let Some(id) = instrument.and_then(|i| i.id.filter(|_| i.plugin.is_some())) {
                    let owner = sounder_plugin::Owner::Chain(id);
                    super::devices::window_button(ui, controller, owner, actions);
                    if ui.button("Parameters…").clicked() {
                        actions.push(ShowAction::PluginParams(owner).into());
                    }
                }
                if let Some(id) = instrument.and_then(|i| i.id.filter(|_| i.is_patch())) {
                    super::chain_patch::title_row(ui, controller, id, actions);
                }
            });
            let Some(instrument) = instrument else {
                ui.weak("The chain plays no notes.");
                return;
            };
            if instrument.kind == InstrumentKind::Sampler {
                chain_sample_row(ui, controller, track, chain, instrument, actions);
            }
            macro_row(ui, controller, track, rack, actions);
            if instrument.is_patch() {
                super::chain_patch::show(ui, controller, instrument, favorites, actions);
                return;
            }
            let owner = ModOwner::Chain(track, chain);
            let kit = controller.mods(owner).ok().map(|place| KitView {
                owner,
                place,
                voices: None,
                own_lfos: Vec::new(),
            });
            let id = instrument.id;
            let target = ParamTarget {
                learn: |index| Some(LearnTarget::Device(id?, index)),
                action: |index, value| {
                    Action::Rack(RackAction::ChainInstrumentParam(track, chain, index, value))
                },
                favorites_of: None,
                favorites: Vec::new(),
                mapping: Some((
                    RackOwner::Instrument(track),
                    MacroSource::ChainInstrument(chain),
                )),
            };
            let view = ParamView {
                controller,
                id_salt: ("chain instrument", track.0, chain),
                infos: sounder_engine::instrument_model_params(&instrument.model()),
                values: &instrument.params,
                target: &target,
            };
            let page = DevicePage {
                layout: layouts::instrument_layout(instrument.kind),
                kit: kit.as_ref(),
                skin: None,
            };
            params::show_device(ui, &view, &page, actions);
            if let Some(kit) = &kit {
                super::mod_page::section(ui, kit, actions);
            }
        });
    });
    let place = Place::RackChain(ChainRef::InstrumentRack(track, chain), None);
    super::dnd::item_target(ui, &frame.response, controller, place, actions);
}

/// Show the sample of a chain sampler with a button that loads another one.
fn chain_sample_row(
    ui: &mut Ui,
    controller: &Controller,
    track: sounder_engine::TrackId,
    chain: usize,
    instrument: &sounder_model::ChainInstrument,
    actions: &mut Vec<Action>,
) {
    let file = instrument.sample.and_then(|index| {
        controller
            .project()
            .track(track)?
            .instrument
            .as_ref()?
            .sample(index)?
            .file
            .as_ref()?
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
    });
    ui.horizontal(|ui| {
        match file {
            Some(name) => ui.label(name),
            None => ui.weak("No sample"),
        };
        if ui.button("Load sample…").clicked() {
            actions.push(DialogAction::ChainSample(track, chain).into());
        }
    });
}

/// Show the eight macros of the instrument rack of `track` as a row of small
/// knobs above the instrument of a chain, so the macros stay in view while
/// the user edits the sound.
fn macro_row(
    ui: &mut Ui,
    controller: &Controller,
    track: sounder_engine::TrackId,
    rack: &RackModel,
    actions: &mut Vec<Action>,
) {
    let Some(values) = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .map(|i| i.params.clone())
    else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Rack").small().weak());
        for index in 0..sounder_model::rack::MACROS {
            let value = values.get(index).copied().unwrap_or(0.0);
            let target = LearnTarget::Instrument(track, index);
            let name = rack.macro_name(index);
            let text = format!("{:.0} %", value * 100.0);
            let wheel = super::params::wheel_hint(ui.ctx());
            let response = sounder_ui::knob::knob(
                ui,
                value,
                &sounder_ui::knob::KnobText {
                    name: &name,
                    value: &text,
                    mark: &super::learn::mark_text(controller, target),
                },
                false,
                &sounder_ui::knob::KnobStyle::Ring,
            )
            .hint(format!("{name}: a macro of the rack. Drag{wheel} to change it, double-click for 0. Right-click a knob of the instrument to map it."));
            super::track_controls::learn_menu_without_mark(&response, controller, target, actions);
            let (rect, style) = (response.rect, sounder_ui::knob::KnobStyle::Ring);
            sounder_ui::knob::ticks(ui, rect, value, &MACRO, &style);
            let mut new = snap::turned(ui, &response, response.id, &MACRO, value);
            if response.dragged() {
                new = new.or(snap::dragged(ui, &response, response.id, &MACRO, value));
            }
            if response.double_clicked() {
                actions.push(InstrumentAction::Param(track, index, 0.0).into());
            } else if let Some(next) = new {
                actions.push(InstrumentAction::Param(track, index, next).into());
            }
        }
    });
}

/// The steps and the marks of a macro.
const MACRO: ParamInfo = ParamInfo::linear("Macro", 0.0, 1.0, 0.0, Unit::Percent);

/// Show a collapsed list of the macro names with a text field for each.
/// A name changes when the field loses the focus.
fn macro_names(ui: &mut Ui, owner: RackOwner, rack: &RackModel, actions: &mut Vec<Action>) {
    CollapsingHeader::new("Macro names")
        .id_salt(("macro names", owner))
        .show(ui, |ui| {
            Grid::new(("macro names grid", owner)).show(ui, |ui| {
                for index in 0..sounder_model::rack::MACROS {
                    let id = Id::unique(("macro name edit", owner, index));
                    let mut text = ui
                        .data(|d| d.get_temp::<String>(id))
                        .unwrap_or_else(|| rack.macro_name(index));
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .desired_width(90.0)
                            .hint_text(format!("Macro {}", index + 1)),
                    );
                    if response.changed() {
                        ui.data_mut(|d| d.insert_temp(id, text.clone()));
                    }
                    if response.lost_focus() {
                        ui.data_mut(|d| d.remove::<String>(id));
                        actions.push(RackAction::RenameMacro(owner, index, text).into());
                    }
                    if index % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        });
}

/// Show the devices of a chain (a rack chain or a pad chain) and a button that adds a device.
pub fn chain_devices(
    ui: &mut Ui,
    controller: &Controller,
    chain: ChainRef,
    devices: &[DeviceModel],
    midi: bool,
    actions: &mut Vec<Action>,
) {
    chain_boxes(ui, controller, chain, devices, midi, actions);
    add_effect(ui, controller, chain, midi, actions);
}

/// Show the boxes of the devices of a chain. Give the rectangle of each box.
pub fn chain_boxes(
    ui: &mut Ui,
    controller: &Controller,
    chain: ChainRef,
    devices: &[DeviceModel],
    midi: bool,
    actions: &mut Vec<Action>,
) -> Vec<egui::Rect> {
    let mut rects = Vec::with_capacity(devices.len());
    for (position, device) in devices.iter().enumerate() {
        let response = egui::Frame::group(ui.style())
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    super::devices::device_box(ui, controller, device, actions);
                });
            })
            .response;
        accept_chain_drop(ui, &response, controller, chain, Some(position), actions);
        response.context_menu(|ui| {
            ui.label(RichText::new(device.name()).strong());
            ui.menu_button("Insert before", |ui| {
                effects(ui, controller, chain, Some(position), midi, actions);
            });
            ui.menu_button("Insert after", |ui| {
                effects(ui, controller, chain, Some(position + 1), midi, actions);
            });
            if ui.button("Remove").clicked() {
                actions.push(DeviceAction::Remove(device.id).into());
                ui.close();
            }
        });
        rects.push(response.rect);
    }
    rects
}

/// Show the menu "+ Effect" (or "+ MIDI effect") of a chain. It takes dropped devices.
pub fn add_effect(
    ui: &mut Ui,
    controller: &Controller,
    chain: ChainRef,
    midi: bool,
    actions: &mut Vec<Action>,
) {
    let text = if midi { "+ MIDI effect" } else { "+ Effect" };
    let add = ui
        .menu_button(text, |ui| {
            effects(ui, controller, chain, None, midi, actions);
        })
        .response
        .hint("Add a device to the end of the chain, or drop a device here");
    accept_chain_drop(ui, &add, controller, chain, None, actions);
}

/// Accept a device that the user drags from any chain (also from outside the
/// rack) or a browser item, dropped on `response`: it goes to `position` of
/// `chain` (`None`: the end). Ctrl at the drop makes a copy of a device.
fn accept_chain_drop(
    ui: &Ui,
    response: &egui::Response,
    controller: &Controller,
    chain: ChainRef,
    position: Option<usize>,
    actions: &mut Vec<Action>,
) {
    super::dnd::device_target(ui, response, controller, chain, position, actions);
    super::dnd::item_target(
        ui,
        response,
        controller,
        Place::RackChain(chain, position),
        actions,
    );
}

/// Show the effects that a chain takes: MIDI effects in a MIDI rack, else audio effects.
fn effects(
    ui: &mut Ui,
    controller: &Controller,
    chain: ChainRef,
    position: Option<usize>,
    midi: bool,
    actions: &mut Vec<Action>,
) {
    if midi {
        for kind in DeviceKind::MIDI_EFFECTS {
            if ui.button(kind.name()).clicked() {
                actions.push(Action::Rack(RackAction::InsertDevice(
                    chain,
                    position,
                    crate::controller::DeviceChoice::Builtin(kind),
                )));
                ui.close();
            }
        }
        return;
    }
    menus::effect_items(
        ui,
        controller,
        false,
        |choice| Action::Rack(RackAction::InsertDevice(chain, position, choice)),
        actions,
    );
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use sounder_engine::InstrumentKind;

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use crate::gui::actions::WindowAction;

    /// AU-4: a macro of an instrument rack has the item "Add automation".
    #[test]
    fn a_macro_of_the_rack_can_get_a_lane() {
        let mut c = offline_controller();
        let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
        let track = c.add_track(NewTrack::Midi(Some(rack)), None).unwrap();
        let instrument = c.project().track(track).unwrap().instrument.clone();
        let rack = instrument.unwrap().rack.unwrap();
        let mut harness = Harness::new_ui_state(
            |ui, actions| macro_row(ui, &c, track, &rack, actions),
            Vec::new(),
        );
        harness.get_by_label(&rack.macro_name(2)).click_secondary();
        harness.run();
        harness.get_by_label("Add automation").click();
        harness.run();
        let target = sounder_model::AutomationTarget::Instrument(2);
        let channel = sounder_engine::ChannelTarget::Track(track);
        assert_eq!(
            harness.state().as_slice(),
            [Action::Window(WindowAction::Show(ShowAction::Automation(
                channel, target
            )))]
        );
    }
}
