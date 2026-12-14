//! The MIDI window: input and output devices, the computer keyboard, the
//! recording grid and the MIDI learn connections.

use eframe::egui::{self, ComboBox, Grid, RichText, Ui};
use sounder_engine::Quantization;
use sounder_io::midi::MidiPort;

use super::actions::Action;
use super::keyboard::ComputerKeyboard;
use crate::controller::{Controller, midi_inputs, midi_outputs};

/// The MIDI ports, read when the window opens and on "Refresh".
#[derive(Debug, Default)]
pub struct MidiPorts {
    inputs: Vec<MidiPort>,
    outputs: Vec<MidiPort>,
    error: Option<String>,
}

impl MidiPorts {
    /// Read the ports from the system.
    pub fn read() -> Self {
        match (midi_inputs(), midi_outputs()) {
            (Ok(inputs), Ok(outputs)) => Self {
                inputs,
                outputs,
                error: None,
            },
            (Err(error), _) | (_, Err(error)) => Self {
                error: Some(error),
                ..Self::default()
            },
        }
    }
}

/// Show the MIDI window. Add the actions of the user to `actions`.
pub fn window(
    ctx: &egui::Context,
    open: &mut bool,
    controller: &Controller,
    ports: &mut MidiPorts,
    keyboard: &mut ComputerKeyboard,
    actions: &mut Vec<Action>,
) {
    egui::Window::new("MIDI")
        .open(open)
        .default_width(420.0)
        .show(ctx, |ui| {
            devices(ui, controller, ports, actions);
            ui.separator();
            ui.checkbox(
                &mut keyboard.enabled,
                "Computer keyboard plays the armed track",
            )
            .on_hover_text(
                "Keys A to L: white keys. W E T Y U O P: black keys. Z X: octave. C V: velocity.",
            );
            ui.label(format!(
                "Octave of the A key: C{} · velocity {}",
                keyboard.octave(),
                keyboard.velocity()
            ));
            ui.separator();
            record_grid(ui, controller, actions);
            ui.separator();
            learned(ui, controller, actions);
        });
}

fn devices(ui: &mut Ui, controller: &Controller, ports: &mut MidiPorts, actions: &mut Vec<Action>) {
    if let Some(error) = &ports.error {
        ui.colored_label(egui::Color32::LIGHT_RED, error);
    }
    Grid::new("midi_devices").num_columns(2).show(ui, |ui| {
        ui.label("Input");
        let current = controller.midi_input_port().cloned();
        port_menu(ui, "midi_in", current.as_ref(), &ports.inputs, |id| {
            actions.push(Action::MidiInput(id));
        });
        ui.end_row();
        ui.label("Output");
        let current = controller.midi_output_port();
        port_menu(ui, "midi_out", current.as_ref(), &ports.outputs, |id| {
            actions.push(Action::MidiOutput(id));
        });
        ui.end_row();
    });
    if ui.button("Refresh").clicked() {
        *ports = MidiPorts::read();
    }
}

/// Show a menu of ports with a "None" entry. `select` gets the ID of the selected port.
fn port_menu(
    ui: &mut Ui,
    id: &str,
    current: Option<&MidiPort>,
    ports: &[MidiPort],
    mut select: impl FnMut(Option<String>),
) {
    ComboBox::from_id_salt(id)
        .width(300.0)
        .selected_text(current.map_or("None", |p| p.name.as_str()))
        .show_ui(ui, |ui| {
            if ui.selectable_label(current.is_none(), "None").clicked() {
                select(None);
            }
            for port in ports {
                let selected = current.is_some_and(|c| c.id == port.id);
                if ui.selectable_label(selected, &port.name).clicked() {
                    select(Some(port.id.clone()));
                }
            }
        });
}

fn record_grid(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label("Record quantization");
        let mut quantization = controller.record_quantization();
        ComboBox::from_id_salt("record_quantization")
            .selected_text(quantization.to_string())
            .show_ui(ui, |ui| {
                for value in Quantization::ALL {
                    if ui
                        .selectable_value(&mut quantization, value, value.to_string())
                        .changed()
                    {
                        actions.push(Action::RecordQuantization(quantization));
                    }
                }
            });
    });
}

fn learned(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.label(RichText::new("MIDI learn").strong());
    if let Some(target) = controller.learn_waiting() {
        ui.horizontal(|ui| {
            ui.label(format!("Move a MIDI controller for the {target}."));
            if ui.button("Cancel").clicked() {
                actions.push(Action::CancelLearn);
            }
        });
    }
    if controller.learned().is_empty() {
        ui.weak("No connections. Click \"L\" next to a parameter, or right-click a fader or a pan control.");
    }
    for ((channel, cc), target) in controller.learned() {
        ui.horizontal(|ui| {
            ui.label(format!("CC {cc} (channel {}) → {target}", channel + 1));
            if ui.small_button("✕").on_hover_text("Remove").clicked() {
                actions.push(Action::ForgetLearn(*target));
            }
        });
    }
}
