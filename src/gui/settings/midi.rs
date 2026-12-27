//! The tab "MIDI" of the Settings window: the ports, the clock and the control
//! surfaces.

use eframe::egui::{self, ComboBox, Grid, Ui};
use sounder_io::midi::MidiPort;

use super::SettingsUi;
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::settings::{Settings, SurfaceKind, SurfaceSetting};

impl SettingsUi {
    pub(super) fn midi_section(&mut self, ui: &mut Ui) {
        ui.strong("MIDI");
        let draft = &mut self.draft;
        Grid::new("settings-midi").num_columns(2).show(ui, |ui| {
            ui.label("MIDI inputs");
            ui.vertical(|ui| {
                if self.midi_inputs.is_empty() {
                    ui.weak("No MIDI input ports.");
                }
                for port in &self.midi_inputs {
                    toggle_id(ui, &mut draft.midi_inputs, &port.id, &port.name);
                }
            });
            ui.end_row();
            ui.label("MIDI outputs");
            ui.vertical(|ui| {
                if self.midi_outputs.is_empty() {
                    ui.weak("No MIDI output ports.");
                }
                for port in &self.midi_outputs {
                    ui.horizontal(|ui| {
                        toggle_id(ui, &mut draft.midi_outputs, &port.id, &port.name);
                        toggle_id(ui, &mut draft.clock_outputs, &port.name, "Clock")
                            .hint("Send the MIDI clock, start, stop and the song position");
                    });
                }
            });
            ui.end_row();
            ui.label("Follow the clock of");
            ComboBox::from_id_salt("clock-follow")
                .width(280.0)
                .selected_text(
                    draft
                        .clock_follow
                        .as_deref()
                        .unwrap_or("None (internal clock)"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.clock_follow, None, "None (internal clock)");
                    for port in &self.midi_inputs {
                        ui.selectable_value(
                            &mut draft.clock_follow,
                            Some(port.name.clone()),
                            &port.name,
                        );
                    }
                });
            ui.end_row();
        });
    }

    /// The control surfaces: a protocol and two ports for each, with a light test.
    pub(super) fn controller_section(&mut self, ui: &mut Ui, controller: &mut Controller) {
        ui.strong("Controllers");
        let open = controller.surfaces();
        let mut remove = None;
        for (index, surface) in self.draft.surfaces.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ComboBox::from_id_salt(("surface-kind", index))
                    .width(150.0)
                    .selected_text(surface.kind.protocol().name())
                    .show_ui(ui, |ui| {
                        for kind in SurfaceKind::ALL {
                            ui.selectable_value(&mut surface.kind, kind, kind.protocol().name());
                        }
                    });
                port_combo(
                    ui,
                    ("surface-in", index),
                    "In",
                    &self.midi_inputs,
                    &mut surface.input,
                );
                port_combo(
                    ui,
                    ("surface-out", index),
                    "Out",
                    &self.midi_outputs,
                    &mut surface.output,
                );
                let open_index = crate::controller::open_surface_index(&open, surface);
                let running = open_index.is_some();
                let test = ui
                    .add_enabled(running, egui::Button::new("Test"))
                    .hint("Light all lights of the surface for two seconds");
                let test = if running {
                    test
                } else {
                    test.why("The surface is not open. Select both ports.")
                };
                if test.clicked()
                    && let Some(open_index) = open_index
                {
                    controller.test_surface(open_index);
                }
                if ui.small_button("✕").hint("Remove the surface").clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            self.draft.surfaces.remove(index);
        }
        if ui
            .button("+ Add a controller")
            .hint(
                "Add a Mackie Control surface or a Launchpad. Do not also select its \
                 ports in the MIDI inputs above.",
            )
            .clicked()
        {
            self.draft.surfaces.push(SurfaceSetting::default());
        }
        if self.draft.surfaces.is_empty() {
            ui.weak("No controllers.");
        }
    }

    /// Put the default values of the tab from `new` into the draft.
    pub(super) fn reset_midi(&mut self, new: Settings) {
        let draft = &mut self.draft;
        draft.midi_inputs = new.midi_inputs;
        draft.midi_outputs = new.midi_outputs;
        draft.clock_outputs = new.clock_outputs;
        draft.clock_follow = new.clock_follow;
        draft.surfaces = new.surfaces;
    }
}

/// A check box for a value in a list: on adds it, off removes it.
fn toggle_id(ui: &mut Ui, list: &mut Vec<String>, value: &str, label: &str) -> egui::Response {
    let mut on = list.iter().any(|v| v == value);
    let response = ui.checkbox(&mut on, label);
    if response.changed() {
        list.retain(|v| v != value);
        if on {
            list.push(value.to_owned());
        }
    }
    response
}

/// Open and close the MIDI ports and set the MIDI clock as in `settings`. Give the errors.
pub(super) fn apply_midi(controller: &mut Controller, settings: &Settings) -> Vec<String> {
    let mut errors = Vec::new();
    for port in controller.midi_input_ports() {
        if !settings.midi_inputs.contains(&port.id) {
            controller.close_midi_input(&port.id);
        }
    }
    for port in controller.midi_output_ports() {
        if !settings.midi_outputs.contains(&port.id) {
            controller.close_midi_output(&port.id);
        }
    }
    for id in &settings.midi_inputs {
        errors.extend(controller.open_midi_input(id).err());
    }
    for id in &settings.midi_outputs {
        errors.extend(controller.open_midi_output(id).err());
    }
    for port in controller.clock_outputs().to_vec() {
        controller.set_clock_output(&port, false);
    }
    for port in &settings.clock_outputs {
        controller.set_clock_output(port, true);
    }
    controller.set_clock_follow(settings.clock_follow.clone());
    errors
}

/// A choice of a MIDI port of a surface by its ID.
fn port_combo(ui: &mut Ui, id: (&str, usize), label: &str, ports: &[MidiPort], value: &mut String) {
    let text = ports.iter().find(|p| &p.id == value).map_or_else(
        || {
            if value.is_empty() {
                "None".to_owned()
            } else {
                value.clone()
            }
        },
        |p| p.name.clone(),
    );
    ui.label(label);
    ComboBox::from_id_salt(id)
        .width(150.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for port in ports {
                ui.selectable_value(value, port.id.clone(), &port.name);
            }
        });
}
