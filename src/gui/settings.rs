//! The Settings window: audio and MIDI devices, theme, threads and files.
//!
//! "Apply" changes the running program and writes the settings file. A change
//! of the output device, the block size, the sample rate or the threads
//! starts the audio output again.

use std::path::PathBuf;

use eframe::egui::{self, ComboBox, DragValue, Grid, RichText, Ui};
use sounder_io::audio::{self, DeviceInfo, OutputRequest};
use sounder_io::midi::MidiPort;

use crate::controller::{Controller, midi_inputs, midi_outputs};
use crate::settings::{MAX_THREADS, Settings, Theme, suggested_threads};

/// The block sizes that the window offers, in frames.
const BLOCK_SIZES: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

/// The sample rates that the window offers, in Hz.
const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

/// The state of the Settings window.
pub struct SettingsUi {
    /// Tells if the window is open.
    pub open: bool,
    /// The settings in the file.
    saved: Settings,
    /// The settings in the window, before "Apply".
    draft: Settings,
    /// The settings file, or `None` if the system has no configuration folder.
    path: Option<PathBuf>,
    outputs: Vec<DeviceInfo>,
    inputs: Vec<DeviceInfo>,
    midi_inputs: Vec<MidiPort>,
    midi_outputs: Vec<MidiPort>,
    /// The text for the cache folder field.
    cache_text: String,
    /// The last message of the window: an error or a confirmation.
    message: Option<(bool, String)>,
}

impl SettingsUi {
    /// Make the window state for the settings of the file at `path`.
    pub fn new(saved: Settings, path: Option<PathBuf>) -> Self {
        Self {
            open: false,
            draft: saved.clone(),
            saved,
            path,
            outputs: Vec::new(),
            inputs: Vec::new(),
            midi_inputs: Vec::new(),
            midi_outputs: Vec::new(),
            cache_text: String::new(),
            message: None,
        }
    }

    /// The theme of the saved settings.
    pub fn theme(&self) -> Theme {
        self.saved.theme
    }

    /// Open or close the window. Opening reads the device lists again.
    pub fn toggle(&mut self, controller: &Controller) {
        self.open = !self.open;
        if !self.open {
            return;
        }
        self.outputs = audio::output_devices().unwrap_or_default();
        self.inputs = audio::input_devices().unwrap_or_default();
        self.midi_inputs = midi_inputs().unwrap_or_default();
        self.midi_outputs = midi_outputs().unwrap_or_default();
        self.draft = self.saved.clone();
        // The MIDI window can change the ports: show the ports that are open now.
        self.draft.midi_input = controller.midi_input_port().map(|port| port.id.clone());
        self.draft.midi_output = controller.midi_output_port().map(|port| port.id);
        self.cache_text = self
            .draft
            .cache_dir
            .as_ref()
            .map_or_else(String::new, |dir| dir.display().to_string());
        self.message = None;
    }

    /// Show the window if it is open.
    pub fn show(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let mut open = self.open;
        egui::Window::new("Settings")
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                self.audio_section(ui);
                ui.separator();
                self.midi_section(ui);
                ui.separator();
                self.other_section(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        self.apply(ctx, controller);
                    }
                    if ui.button("Defaults").clicked() {
                        self.draft = Settings::default();
                        self.cache_text.clear();
                    }
                });
                if let Some((error, text)) = &self.message {
                    let text = RichText::new(text);
                    ui.label(if *error {
                        text.color(egui::Color32::LIGHT_RED)
                    } else {
                        text
                    });
                }
                match &self.path {
                    Some(path) => ui.weak(format!("Settings file: {}", path.display())),
                    None => ui.weak("No configuration folder: the settings are not saved."),
                };
            });
        self.open = open;
    }

    fn audio_section(&mut self, ui: &mut Ui) {
        ui.strong("Audio");
        Grid::new("settings-audio").num_columns(2).show(ui, |ui| {
            ui.label("Output device");
            device_combo(ui, "output", &self.outputs, &mut self.draft.output_device);
            ui.end_row();

            ui.label("Block size");
            option_combo(
                ui,
                "block",
                &BLOCK_SIZES,
                &mut self.draft.block_size,
                "Driver default",
                |frames| format!("{frames} frames"),
            );
            ui.end_row();

            ui.label("Sample rate");
            option_combo(
                ui,
                "rate",
                &SAMPLE_RATES,
                &mut self.draft.sample_rate,
                "Device default",
                |hz| format!("{hz} Hz"),
            );
            ui.end_row();

            ui.label("Input device (recording)");
            device_combo(ui, "input", &self.inputs, &mut self.draft.input_device);
            ui.end_row();
        });
    }

    fn midi_section(&mut self, ui: &mut Ui) {
        ui.strong("MIDI");
        Grid::new("settings-midi").num_columns(2).show(ui, |ui| {
            ui.label("MIDI input");
            port_combo(ui, "midi-in", &self.midi_inputs, &mut self.draft.midi_input);
            ui.end_row();
            ui.label("MIDI output");
            port_combo(
                ui,
                "midi-out",
                &self.midi_outputs,
                &mut self.draft.midi_output,
            );
            ui.end_row();
        });
    }

    fn other_section(&mut self, ui: &mut Ui) {
        ui.strong("Interface and processing");
        Grid::new("settings-other").num_columns(2).show(ui, |ui| {
            ui.label("Theme");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.draft.theme, Theme::Dark, "Dark");
                ui.radio_value(&mut self.draft.theme, Theme::Light, "Light");
            });
            ui.end_row();

            ui.label("Worker threads");
            ui.horizontal(|ui| {
                ui.add(DragValue::new(&mut self.draft.threads).range(0..=MAX_THREADS))
                    .on_hover_text(
                        "0: all tracks on the audio thread. More threads help with many \
                         tracks on a quiet system. On a busy system they can cause underruns.",
                    );
                if ui
                    .small_button(format!("Use {}", suggested_threads()))
                    .clicked()
                {
                    self.draft.threads = suggested_threads();
                }
            });
            ui.end_row();

            ui.label("Stream from disk above");
            ui.add(
                DragValue::new(&mut self.draft.stream_threshold)
                    .range(0.0..=3_600.0)
                    .suffix(" s"),
            );
            ui.end_row();

            ui.label("Cache folder");
            ui.add(
                egui::TextEdit::singleline(&mut self.cache_text)
                    .hint_text("System temporary folder"),
            )
            .on_hover_text("Sounder uses a new folder at the next start.");
            ui.end_row();
        });
    }

    /// Apply the settings to the program and write the settings file.
    fn apply(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let cache = self.cache_text.trim();
        self.draft.cache_dir = (!cache.is_empty()).then(|| PathBuf::from(cache));
        let draft = self.draft.clone();
        let mut errors = Vec::new();

        controller.set_output_request(OutputRequest {
            device_id: draft.output_device.clone(),
            block_size: draft.block_size,
            sample_rate: draft.sample_rate,
        });
        controller.set_input_device(draft.input_device.clone());
        if draft.midi_input != controller.midi_input_port().map(|p| p.id.clone())
            && let Err(error) = controller.open_midi_input(draft.midi_input.as_deref())
        {
            errors.push(error);
        }
        if draft.midi_output != controller.midi_output_port().map(|p| p.id)
            && let Err(error) = controller.open_midi_output(draft.midi_output.as_deref())
        {
            errors.push(error);
        }
        if let Err(error) = controller.set_threads(draft.threads) {
            errors.push(error);
        }
        controller.set_stream_threshold(draft.stream_threshold);
        apply_theme(ctx, draft.theme);

        if let Some(path) = &self.path
            && let Err(error) = draft.save(path)
        {
            errors.push(error);
        }
        self.saved = draft;
        self.message = Some(if errors.is_empty() {
            (false, "Settings applied and saved.".to_owned())
        } else {
            (true, errors.join(" "))
        });
    }
}

/// Use a theme in the window.
pub fn apply_theme(ctx: &egui::Context, theme: Theme) {
    ctx.set_theme(match theme {
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });
}

/// A choice of an audio device. `None` is the default device.
fn device_combo(ui: &mut Ui, id: &str, devices: &[DeviceInfo], value: &mut Option<String>) {
    let text = value.as_ref().map_or_else(
        || "System default".to_owned(),
        |selected| {
            devices
                .iter()
                .find(|d| &d.id == selected)
                .map_or_else(|| selected.clone(), |d| d.name.clone())
        },
    );
    ComboBox::from_id_salt(id)
        .selected_text(text)
        .width(280.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "System default");
            for device in devices {
                let label = if device.is_default {
                    format!("{} (default)", device.name)
                } else {
                    device.name.clone()
                };
                ui.selectable_value(value, Some(device.id.clone()), label)
                    .on_hover_text(&device.id);
            }
        });
}

/// A choice of a MIDI port. `None` is no port.
fn port_combo(ui: &mut Ui, id: &str, ports: &[MidiPort], value: &mut Option<String>) {
    let text = value.as_ref().map_or_else(
        || "None".to_owned(),
        |selected| {
            ports
                .iter()
                .find(|p| &p.id == selected)
                .map_or_else(|| selected.clone(), |p| p.name.clone())
        },
    );
    ComboBox::from_id_salt(id)
        .selected_text(text)
        .width(280.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "None");
            for port in ports {
                ui.selectable_value(value, Some(port.id.clone()), &port.name);
            }
        });
}

/// A choice of a number from `values` or `None` (the default).
fn option_combo(
    ui: &mut Ui,
    id: &str,
    values: &[u32],
    value: &mut Option<u32>,
    default: &str,
    label: impl Fn(u32) -> String,
) {
    let text = value.map_or_else(|| default.to_owned(), &label);
    ComboBox::from_id_salt(id)
        .selected_text(text)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, default);
            for &option in values {
                ui.selectable_value(value, Some(option), label(option));
            }
        });
}
