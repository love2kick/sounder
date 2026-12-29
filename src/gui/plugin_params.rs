//! The window with all parameters of a plugin and a search field.
//!
//! The plugin box offers it for plugins with more than 64 parameters. The
//! favorites row of the box stays the place for the parameters that the user
//! changes often.

use eframe::egui::{self, Slider, TextEdit};
use sounder_dsp::param::ParamInfo;
use sounder_engine::{instrument_model_params, model_params};
use sounder_model::LearnTarget;
use sounder_plugin::Owner;
use sounder_ui::snap::{self, Rail};

use super::actions::{Action, DeviceAction, InstrumentAction, RackAction};
use super::info::Hint;
use crate::controller::Controller;

/// The state of the parameter window.
#[derive(Default)]
pub struct PluginParamsUi {
    /// The plugin of the open window, or `None` if the window is closed.
    owner: Option<Owner>,
    search: String,
}

impl PluginParamsUi {
    /// Open the window for the plugin of `owner` with an empty search.
    pub fn open(&mut self, owner: Owner) {
        self.owner = Some(owner);
        self.search.clear();
    }

    /// Show the window if it is open. The window closes when the plugin is gone.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some(owner) = self.owner else {
            return;
        };
        let Some((name, infos, values)) = plugin_params(controller, owner) else {
            self.owner = None;
            return;
        };
        let mut open = true;
        egui::Window::new(format!("{name} · parameters"))
            .id(egui::Id::unique("plugin parameters"))
            .open(&mut open)
            .default_size([380.0, 420.0])
            .show(ctx, |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Search the parameter names")
                        .desired_width(f32::INFINITY),
                );
                let query = self.search.trim().to_lowercase();
                let found: Vec<usize> = (0..infos.len())
                    .filter(|&i| query.is_empty() || infos[i].name.to_lowercase().contains(&query))
                    .collect();
                ui.weak(format!("{} of {} parameters", found.len(), infos.len()));
                ui.separator();
                egui::ScrollArea::vertical().show_rows(ui, 20.0, found.len(), |ui, rows| {
                    for &index in &found[rows] {
                        param_row(
                            ui,
                            controller,
                            owner,
                            &infos[index],
                            index,
                            values[index],
                            actions,
                        );
                    }
                });
            });
        if !open {
            self.owner = None;
        }
    }
}

/// Give the name, the parameter descriptions and the values of the plugin of `owner`.
fn plugin_params(
    controller: &Controller,
    owner: Owner,
) -> Option<(String, &'static [ParamInfo], Vec<f32>)> {
    let name = controller.plugin_ref(owner)?.name.clone();
    let (infos, values) = match owner {
        Owner::Device(id) => {
            let device = controller.project().device(id)?;
            (model_params(device), &device.params)
        }
        Owner::Instrument(track) => {
            let instrument = controller.project().track(track)?.instrument.as_ref()?;
            (instrument_model_params(instrument), &instrument.params)
        }
        Owner::Chain(id) => {
            let instrument = controller.project().chain_instrument(id)?;
            (
                instrument_model_params(&instrument.model()),
                &instrument.params,
            )
        }
    };
    let values = (0..infos.len())
        .map(|i| values.get(i).copied().unwrap_or(infos[i].default))
        .collect();
    Some((name, infos, values))
}

/// Show one parameter: the name, a slider and the value text.
fn param_row(
    ui: &mut egui::Ui,
    controller: &Controller,
    owner: Owner,
    info: &ParamInfo,
    index: usize,
    value: f32,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        let mut position = info.to_normalized(value);
        ui.add_sized([140.0, 18.0], egui::Label::new(&*info.name).truncate());
        let slider = ui.add(Slider::new(&mut position, 0.0..=1.0).show_value(false));
        let rail = Rail {
            rect: slider.rect,
            is_vertical: false,
            handle: snap::handle_half(ui, slider.rect),
        };
        let mut dragged = value;
        let slider = snap::slide(ui, &slider, rail, info, &mut dragged);
        let turned = snap::turned(ui, &slider, slider.id, info, value);
        let menu = (slider.clone()).hint("Right-click for automation and MIDI learn");
        let target = match owner {
            Owner::Device(id) | Owner::Chain(id) => LearnTarget::Device(id, index),
            Owner::Instrument(track) => LearnTarget::Instrument(track, index),
        };
        super::track_controls::learn_menu(&menu, controller, target, actions);
        let keys = info.from_normalized(position);
        let moved = if dragged == value { keys } else { dragged };
        if let Some(value) = turned.or(slider.changed().then_some(moved)) {
            actions.push(match owner {
                Owner::Device(id) => Action::Device(DeviceAction::Param(id, index, value)),
                Owner::Instrument(track) => {
                    Action::Instrument(InstrumentAction::Param(track, index, value))
                }
                Owner::Chain(id) => Action::Rack(RackAction::ChainPluginParam(id, index, value)),
            });
        }
        ui.weak(info.format(value));
    });
}
