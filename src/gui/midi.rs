//! The MIDI window: input and output ports, the MIDI clock, the computer
//! keyboard, the recording grid and the MIDI learn connections.

use eframe::egui::{self, Grid, RichText, Ui};
use sounder_dsp::param::note_name;
use sounder_io::midi::MidiPort;

use super::actions::{Action, MidiAction};
use super::keyboard::ComputerKeyboard;
use super::midi_ports;
use super::shortcuts::{Shortcut, menu_check};
use super::tools::learn_text;
use super::ui_driver::person_only;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The MIDI ports, read when the window opens and on "Refresh".
#[derive(Debug, Default)]
pub struct MidiPorts {
    inputs: Vec<MidiPort>,
    outputs: Vec<MidiPort>,
    error: Option<String>,
    /// The change of the ports that the lists show (see [`Controller::midi_ports_revision`]).
    revision: u64,
}

impl MidiPorts {
    /// Read the ports from the system.
    pub fn read(controller: &Controller) -> Self {
        let (lists, error) = match controller.midi_port_lists() {
            Ok(lists) => (lists, None),
            Err(error) => (Default::default(), Some(error)),
        };
        Self {
            inputs: lists.inputs,
            outputs: lists.outputs,
            error,
            revision: controller.midi_ports_revision(),
        }
    }
}

/// Show the MIDI window. Add the actions of the user to `actions`.
pub fn window(
    ctx: &egui::Context,
    open: &mut bool,
    controller: &Controller,
    ports: &mut MidiPorts,
    (keyboard, in_scale): (&mut ComputerKeyboard, &mut bool),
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
            .hint(
                "Keys A to L: white keys. W E T Y U O P: black keys. Z X: octave. C V: velocity. \
                 A track gets the notes if its MIDI input is \"All ports\" or \"Computer keyboard\".",
            );
            scale_switch(ui, controller, in_scale);
            ui.label(format!(
                "Note of the A key: {} · velocity {}",
                note_name(keyboard.lowest_note()),
                keyboard.velocity()
            ));
            ui.separator();
            ui.weak(format!(
                "Record quantization: {}. Change it in the transport bar: Record ⏷, or in the quantize settings of the clip editor (Ctrl+Shift+U).",
                controller.record_quantization()
            ));
            ui.separator();
            learned(ui, controller, actions);
        });
}

/// Show the switch "Keys in scale". Tell if the user changed `on`.
pub fn scale_switch(ui: &mut Ui, controller: &Controller, on: &mut bool) -> bool {
    let scale = controller.keys_scale();
    let entry = ("Keys in scale", Shortcut::KeysInScale.into());
    let response = menu_check(ui, scale.is_ok(), on, entry);
    match scale {
        Err(reason) => response.why(reason).changed(),
        Ok(scale) => response
            .hint_with(|| {
                format!(
                    "The keys play only the notes of {}: A to L from the root, Q to P one octave \
                     higher. The pads of a drum machine stay on their keys.",
                    scale.name()
                )
            })
            .changed(),
    }
}

fn devices(ui: &mut Ui, controller: &Controller, ports: &mut MidiPorts, actions: &mut Vec<Action>) {
    if ports.revision != controller.midi_ports_revision() {
        *ports = MidiPorts::read(controller);
    }
    if let Some(error) = &ports.error {
        ui.colored_label(super::theme::Palette::of_ui(ui).error, error);
    }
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
                    midi_ports::light(ui, controller, port);
                    let open = controller.midi_input_is_on(&port.id);
                    // The settings keep the choice: agents do not change it.
                    person_only(ui, |ui| {
                        let label = ui.selectable_label(open, port.label());
                        if midi_ports::port_hint(label, controller, &ports.inputs, port).clicked() {
                            actions.push(MidiAction::InputPort(port.clone(), !open).into());
                        }
                    });
                    let following = follow == Some(port.name.as_str());
                    if ui
                        .selectable_label(following, "Follow clock")
                        .hint("Follow the tempo, start, stop and song position of this port")
                        .clicked()
                    {
                        let port = (!following).then(|| port.name.clone());
                        actions.push(MidiAction::ClockFollow(port).into());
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
                    if ui.selectable_label(open, port.label()).clicked() {
                        actions.push(MidiAction::OutputPort(port.id.clone(), !open).into());
                    }
                    let clock = controller.clock_outputs().contains(&port.name);
                    if ui
                        .selectable_label(clock, "Clock")
                        .hint("Send the MIDI clock, start, stop and the song position")
                        .clicked()
                    {
                        actions.push(MidiAction::ClockOutput(port.name.clone(), !clock).into());
                    }
                });
            }
        });
        ui.end_row();
    });
    ui.horizontal(|ui| {
        if ui.button("Refresh").clicked() {
            *ports = MidiPorts::read(controller);
        }
        ui.weak("Click a port to open or close it. An input stays open or closed at the next start. Settings saves the outputs.");
    });
}

fn learned(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("MIDI learn").strong());
        let mut on = controller.map_mode();
        if ui
            .toggle_value(&mut on, "Map mode")
            .hint("Click a parameter control, then move a controller on your MIDI device. Click again to turn it off.")
            .changed()
        {
            actions.push(MidiAction::SetMapMode(on).into());
        }
    });
    if let Some(target) = controller.learn_waiting() {
        ui.horizontal(|ui| {
            let name = controller.control_name(target);
            ui.label(learn_text(controller, target, &name));
            if ui.button("Cancel").clicked() {
                actions.push(MidiAction::CancelLearn.into());
            }
        });
    }
    if controller.learned().is_empty() {
        ui.weak("No connections. Click \"L\" next to a parameter, or right-click a fader or a pan control.");
    }
    for (source, target) in controller.learned() {
        ui.horizontal(|ui| {
            let name = controller.control_name(*target);
            ui.label(format!("{source} → {name}"));
            if ui.small_button("✕").hint("Remove").clicked() {
                actions.push(MidiAction::ForgetLearn(*target).into());
            }
        });
    }
}
