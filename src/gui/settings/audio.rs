//! The tab "Audio" of the Settings window: the devices, the threads, the
//! priority, the disk streams and the cue output.

use eframe::egui::{ComboBox, DragValue, Grid, Ui};
use sounder_io::audio::DeviceInfo;

use super::SettingsUi;
use crate::gui::info::Hint;
use crate::settings::{LISTENING_TIMES, MAX_THREADS, Settings, suggested_threads};

impl SettingsUi {
    pub(super) fn audio_section(&mut self, ui: &mut Ui) {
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

    /// Show the threads, the priority, the disk streams and the cue output.
    pub(super) fn processing_section(&mut self, ui: &mut Ui) {
        ui.strong("Processing");
        Grid::new("settings-other").num_columns(2).show(ui, |ui| {
            ui.label("Worker threads");
            ui.horizontal(|ui| {
                ui.add(DragValue::new(&mut self.draft.threads).range(0..=MAX_THREADS))
                    .hint(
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

            ui.label("Real-time priority");
            ui.checkbox(&mut self.draft.realtime, "Audio thread and worker threads")
                .on_hover_text(
                    "Ask the system for real-time priority (Linux: also through RTKit, \
                     Windows: \"Pro Audio\", macOS: only the worker threads need it). \
                     Other programs then cannot stop the audio work. A hang in a plugin \
                     that runs in the Sounder process can then stop Sounder.",
                );
            ui.end_row();

            ui.label("Stream from disk above");
            ui.add(
                DragValue::new(&mut self.draft.stream_threshold)
                    .range(0.0..=3_600.0)
                    .suffix(" s"),
            );
            ui.end_row();

            ui.label("Cue output");
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.draft.cue_output, "Preview on channels 3 and 4")
                    .hint(
                        "The browser preview plays on the outputs 3 and 4 (headphones), not in \
                         the master. The output device needs 4 or more channels.",
                    );
                ui.add_enabled(
                    self.draft.cue_output,
                    DragValue::new(&mut self.draft.cue_volume)
                        .range(-60.0..=12.0)
                        .speed(0.2)
                        .suffix(" dB"),
                )
                .hint("The volume of the cue output");
            });
            ui.end_row();

            ui.label("Browser preview");
            ui.checkbox(
                &mut self.draft.preview_loudness,
                "Preview at equal loudness",
            )
            .hint(
                "On: Sounder makes quiet files louder and loud files quieter, only for the \
                 preview. Off: each file plays with its own level.",
            );
            ui.end_row();

            ui.label("Show the listening time after");
            let name = |after: Option<u32>| {
                after.map_or_else(|| "Off".to_owned(), |minutes| format!("{minutes} minutes"))
            };
            ComboBox::from_id_salt("settings-listening")
                .selected_text(name(self.draft.listening_time_after))
                .show_ui(ui, |ui| {
                    for after in LISTENING_TIMES {
                        ui.selectable_value(
                            &mut self.draft.listening_time_after,
                            after,
                            name(after),
                        );
                    }
                })
                .response
                .hint(
                    "After this time with sound, without a break of 5 minutes, the time shows \
                     next to \"Dim\". Nothing else happens. The hint of \"Dim\" always has the \
                     time.",
                );
            ui.end_row();
        });
    }

    /// Put the default values of the tab from `new` into the draft.
    pub(super) fn reset_audio(&mut self, new: Settings) {
        let draft = &mut self.draft;
        draft.output_device = new.output_device;
        draft.block_size = new.block_size;
        draft.sample_rate = new.sample_rate;
        draft.input_device = new.input_device;
        draft.threads = new.threads;
        draft.realtime = new.realtime;
        draft.stream_threshold = new.stream_threshold;
        draft.cue_output = new.cue_output;
        draft.cue_volume = new.cue_volume;
        draft.preview_loudness = new.preview_loudness;
        draft.listening_time_after = new.listening_time_after;
    }
}

/// The block sizes that the window offers, in frames.
const BLOCK_SIZES: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];

/// Give the next larger block size after `current` (frames), or `None` if no
/// larger one is offered. An unknown size (`None`) counts as 512 frames.
pub fn next_block_size(current: Option<u32>) -> Option<u32> {
    let current = current.unwrap_or(512);
    BLOCK_SIZES.into_iter().find(|&size| size > current)
}

/// The sample rates that the window offers, in Hz.
const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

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
                    .hint(&device.id);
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
