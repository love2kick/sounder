//! The MIDI window: input and output ports, the MIDI clock, the computer
//! keyboard, the recording grid and the MIDI learn connections.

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
                "Computer keyboard plays the MIDI tracks",
            )
            .on_hover_text(
                "Keys A to L: white keys. W E T Y U O P: black keys. Z X: octave. C V: velocity. \
                 A track gets the notes if its MIDI input is \"All ports\" or \"Computer keyboard\".",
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
    let open_inputs = controller.midi_input_ports();
    let open_outputs = controller.midi_output_ports();
    let follow = controller.clock_follow();
    Grid::new("midi_devices").num_columns(2).show(ui, |ui| {
        ui.label("Inputs");
        ui.vertical(|ui| {
            if ports.inputs.is_empty() {
                ui.weak("No MIDI input ports.");
            }
            for port in &ports.inputs {
                ui.horizontal(|ui| {
                    let open = open_inputs.iter().any(|p| p.id == port.id);
                    if ui.selectable_label(open, &port.name).clicked() {
                        actions.push(Action::MidiInput(port.id.clone(), !open));
                    }
                    let following = follow == Some(port.name.as_str());
                    if ui
                        .selectable_label(following, "Follow clock")
                        .on_hover_text(
                            "Follow the tempo, start, stop and song position of this port",
                        )
                        .clicked()
                    {
                        let port = (!following).then(|| port.name.clone());
                        actions.push(Action::ClockFollow(port));
                    }
                });
            }
        });
        ui.end_row();
        ui.label("Outputs");
        ui.vertical(|ui| {
            if ports.outputs.is_empty() {
                ui.weak("No MIDI output ports.");
            }
            for port in &ports.outputs {
                ui.horizontal(|ui| {
                    let open = open_outputs.iter().any(|p| p.id == port.id);
                    if ui.selectable_label(open, &port.name).clicked() {
                        actions.push(Action::MidiOutput(port.id.clone(), !open));
                    }
                    let clock = controller.clock_outputs().contains(&port.name);
                    if ui
                        .selectable_label(clock, "Clock")
                        .on_hover_text("Send the MIDI clock, start, stop and the song position")
                        .clicked()
                    {
                        actions.push(Action::ClockOutput(port.name.clone(), !clock));
                    }
                });
            }
        });
        ui.end_row();
    });
    ui.horizontal(|ui| {
        if ui.button("Refresh").clicked() {
            *ports = MidiPorts::read();
        }
        ui.weak("Click a port to open or close it. Settings saves the ports for the next start.");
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
