//! The Settings window: audio and MIDI devices, theme, threads and files.
//!
//! Each change applies at once: it changes the running program and writes the
//! settings file. A number field applies at the end of its drag, the cache
//! folder at the end of its text edit. A change of the output device, the
//! block size, the sample rate or the threads starts the audio output again.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, ComboBox, DragValue, Grid, RichText, Ui};
use sounder_io::audio::{self, DeviceInfo, OutputRequest};
use sounder_io::midi::MidiPort;

use crate::controller::{Controller, Rescan, midi_inputs, midi_outputs};
use crate::gui::info::Hint;
use crate::settings::{
    MAX_THREADS, MAX_ZOOM, MIN_ZOOM, SIDE_BY_SIDE_WIDTH, Settings, StartWith, SurfaceKind,
    SurfaceSetting, Theme, ZOOM_STEP, clamp_zoom, suggested_threads,
};
use sounder_model::PluginFormat;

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

/// The points that "Larger text" adds to each text style.
pub const LARGER_TEXT: f32 = 1.5;

/// The state of the Settings window.
pub struct SettingsUi {
    /// Tells if the window is open.
    pub open: bool,
    /// The settings in the file.
    saved: Settings,
    /// The settings in the window.
    draft: Settings,
    /// The settings of the window that the program uses: a difference to
    /// `draft` is a change to apply.
    applied: Settings,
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
    /// The text for a new browser folder.
    folder_text: String,
    /// The result of an open folder dialog.
    folder_dialog: Option<Receiver<Option<PathBuf>>>,
    /// The text for a new folder that agents can use.
    agent_folder_text: String,
}

impl SettingsUi {
    /// Make the window state for the settings of the file at `path`.
    pub fn new(saved: Settings, path: Option<PathBuf>) -> Self {
        Self {
            open: false,
            draft: saved.clone(),
            applied: saved.clone(),
            saved,
            path,
            outputs: Vec::new(),
            inputs: Vec::new(),
            midi_inputs: Vec::new(),
            midi_outputs: Vec::new(),
            cache_text: String::new(),
            message: None,
            folder_text: String::new(),
            folder_dialog: None,
            agent_folder_text: String::new(),
        }
    }

    /// The theme of the saved settings.
    pub fn theme(&self) -> Theme {
        self.saved.theme
    }

    /// The height of the device panel in points.
    pub fn device_panel_height(&self) -> f32 {
        self.saved.device_panel_height
    }

    /// Keep a new height of the device panel and write the settings file.
    ///
    /// # Errors
    ///
    /// Gives an error text if the file cannot be written.
    pub fn set_device_panel_height(&mut self, height: f32) -> Result<(), String> {
        self.saved.device_panel_height = height;
        self.draft.device_panel_height = height;
        self.applied.device_panel_height = height;
        match &self.path {
            Some(path) => self.saved.save(path),
            None => Ok(()),
        }
    }

    /// The saved settings.
    pub fn saved(&self) -> &Settings {
        &self.saved
    }

    /// Change the saved settings at once (browser state, folders) and write the file.
    ///
    /// # Errors
    ///
    /// Gives a message if the settings file cannot be written.
    pub fn update(&mut self, change: impl Fn(&mut Settings)) -> Result<(), String> {
        change(&mut self.saved);
        change(&mut self.draft);
        change(&mut self.applied);
        match &self.path {
            Some(path) => self.saved.save(path),
            None => Ok(()),
        }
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
        self.draft.midi_inputs = controller
            .midi_input_ports()
            .into_iter()
            .map(|p| p.id)
            .collect();
        self.draft.midi_outputs = controller
            .midi_output_ports()
            .into_iter()
            .map(|p| p.id)
            .collect();
        self.draft.clock_outputs = controller.clock_outputs().to_vec();
        self.draft.clock_follow = controller.clock_follow().map(str::to_owned);
        self.cache_text = self
            .draft
            .cache_dir
            .as_ref()
            .map_or_else(String::new, |dir| dir.display().to_string());
        self.applied = self.draft.clone();
        self.message = None;
    }

    /// Show the window if it is open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        agent_state: &(bool, String),
    ) {
        let mut open = self.open;
        egui::Window::new("Settings")
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                self.window_section(ui);
                ui.separator();
                self.audio_section(ui);
                ui.separator();
                self.midi_section(ui);
                ui.separator();
                self.controller_section(ui, controller);
                ui.separator();
                self.other_section(ui);
                ui.separator();
                self.folder_section(ui);
                ui.separator();
                plugin_section(ui, controller);
                ui.separator();
                self.agent_section(ui, agent_state);
                ui.separator();
                if ui
                    .button("Defaults")
                    .hint("Use the default settings. They apply at once.")
                    .clicked()
                {
                    self.draft = Settings::default();
                    self.cache_text.clear();
                }
                if let Some((error, text)) = &self.message {
                    let text = RichText::new(text);
                    ui.label(if *error {
                        text.color(super::theme::Palette::of_ui(ui).error)
                    } else {
                        text
                    });
                }
                match &self.path {
                    Some(path) => ui.weak(format!("Settings file: {}", path.display())),
                    None => ui.weak("No configuration folder: the settings are not saved."),
                };
            });
        // Each change applies at once, after a drag of a number field ends.
        if self.draft != self.applied && !ctx.egui_is_using_pointer() {
            self.apply(ctx, controller);
        }
        self.open = open;
    }

    /// Show the interface size, the text size and the start project.
    fn window_section(&mut self, ui: &mut Ui) {
        ui.strong("Window");
        Grid::new("settings-window").num_columns(2).show(ui, |ui| {
            ui.label("Interface size");
            let mut percent = (self.draft.zoom * 100.0).round();
            let changed = ui
                .add(
                    DragValue::new(&mut percent)
                        .range(MIN_ZOOM * 100.0..=MAX_ZOOM * 100.0)
                        .speed(1.0)
                        .suffix(" %"),
                )
                .hint(format!(
                    "The size of all controls and texts, in steps of {:.0} %. Keys: \
                     Ctrl+Alt+= larger, Ctrl+Alt+- smaller, Ctrl+Alt+0 100 %.",
                    ZOOM_STEP * 100.0
                ))
                .changed();
            if changed {
                self.draft.zoom = clamp_zoom(percent / 100.0);
            }
            ui.end_row();

            ui.label("Text");
            ui.checkbox(&mut self.draft.larger_text, "Larger text")
                .hint("All texts are 1.5 points larger. The controls keep their size.");
            ui.end_row();

            ui.label("At start");
            ComboBox::from_id_salt("settings-start")
                .selected_text(self.draft.start_with.label())
                .show_ui(ui, |ui| {
                    for choice in StartWith::ALL {
                        ui.selectable_value(&mut self.draft.start_with, choice, choice.label());
                    }
                })
                .response
                .hint(
                    "The project that opens when Sounder starts without a file. Without the \
                     last project, the default template opens, else the demo.",
                );
            ui.end_row();
        });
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
    fn controller_section(&mut self, ui: &mut Ui, controller: &mut Controller) {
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

    fn other_section(&mut self, ui: &mut Ui) {
        ui.strong("Interface and processing");
        Grid::new("settings-other").num_columns(2).show(ui, |ui| {
            ui.label("Theme");
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.draft.theme, Theme::Dark, "Dark");
                ui.radio_value(&mut self.draft.theme, Theme::Light, "Light");
                ui.radio_value(&mut self.draft.theme, Theme::HighContrast, "High contrast")
                    .hint("Bright text and wider lines on a black background");
            });
            ui.end_row();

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
                    "Ask the system (directly, or through RTKit) for real-time priority. \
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

            ui.label("Warp new loops");
            ui.checkbox(
                &mut self.draft.warp_new_loops,
                "Loops follow the project tempo",
            )
            .hint(
                "An imported loop with a tempo in its name, or with a clear beat, gets warp \
                     with its tempo. Other files keep their speed.",
            );
            ui.end_row();

            ui.label("Cache folder");
            let cache = ui
                .add(
                    egui::TextEdit::singleline(&mut self.cache_text)
                        .hint_text("System temporary folder"),
                )
                .hint("Sounder uses a new folder at the next start.");
            if cache.lost_focus() {
                let text = self.cache_text.trim();
                self.draft.cache_dir = (!text.is_empty()).then(|| PathBuf::from(text));
            }
            ui.end_row();

            ui.label("Bottom area");
            ui.checkbox(
                &mut self.draft.side_by_side,
                "Devices and clip side by side",
            )
            .hint_with(|| {
                format!(
                    "In a window wider than {SIDE_BY_SIDE_WIDTH} points, the clip editor and the \
                     devices show at the same time. The devices are on the right."
                )
            });
            ui.end_row();

            ui.label("Space starts at");
            ui.horizontal(|ui| {
                for (start, name) in crate::settings::SpaceStart::ALL {
                    ui.radio_value(&mut self.draft.space_start, start, name);
                }
            })
            .response
            .hint(
                "Start marker: Space and Play start at the ▶ of the timeline ruler. Play position: \
                 they continue from the last stop. Shift+Space always continues.",
            );
            ui.end_row();

            ui.label("Play frame rate");
            ui.horizontal(|ui| {
                for rate in crate::settings::PLAY_FRAME_RATES {
                    ui.radio_value(&mut self.draft.play_frame_rate, rate, format!("{rate} fps"));
                }
            })
            .response
            .hint(
                "The frames per second of the window while the transport plays. A lower rate \
                 uses less CPU, the play head and the meters move less smoothly.",
            );
            ui.end_row();

            ui.label("Frame times");
            ui.checkbox(
                &mut self.draft.show_frame_times,
                "Show the frame rate in the info view",
            )
            .hint("The frames per second of the window and the time of one frame, for tests");
            ui.end_row();

            ui.label("Clip editor");
            ui.vertical(|ui| {
                ui.checkbox(
                    &mut self.draft.open_recorded_clip,
                    "Open the clip after a slot recording",
                );
                ui.checkbox(&mut self.draft.play_steps, "Play steps on click")
                    .hint("A click that sets a step in the step view also plays the pad");
            });
            ui.end_row();
        });
    }

    /// Show the user folders of the browser. A change applies and saves at once.
    fn folder_section(&mut self, ui: &mut Ui) {
        ui.strong("Browser folders");
        ui.weak("The browser shows the samples, kits and presets in these folders.");
        if let Some(path) = self
            .folder_dialog
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            self.folder_dialog = None;
            if let Some(path) = path {
                self.add_folder(path);
            }
        }
        let mut remove = None;
        for (index, folder) in self.saved.user_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button("✕")
                    .hint("Remove the folder from the browser")
                    .clicked()
                {
                    remove = Some(index);
                }
                let text = folder.display().to_string();
                if folder.is_dir() {
                    ui.label(text);
                } else {
                    ui.colored_label(ui.visuals().error_fg_color, text)
                        .hint("The folder does not exist.");
                }
            });
        }
        if let Some(index) = remove {
            let result = self.update(|s| {
                if index < s.user_folders.len() {
                    s.user_folders.remove(index);
                }
            });
            self.report(result);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.folder_text)
                    .hint_text("Folder path")
                    .desired_width(260.0),
            );
            if ui.button("Add").clicked() && !self.folder_text.trim().is_empty() {
                let path = PathBuf::from(self.folder_text.trim());
                self.folder_text.clear();
                self.add_folder(path);
            }
            if ui
                .add_enabled(self.folder_dialog.is_none(), egui::Button::new("Choose…"))
                .why("A folder dialog is open. Close it first")
                .clicked()
            {
                self.choose_folder(ui.ctx());
            }
        });
    }

    /// Open the folder dialog for a new sample folder of the browser. The
    /// chosen folder goes into the list of the Settings window.
    pub fn choose_folder(&mut self, ctx: &egui::Context) {
        if self.folder_dialog.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // The receiver can be gone when the window closed: nothing to do then.
            let _ = sender.send(rfd::FileDialog::new().pick_folder());
            ctx.request_repaint();
        });
        self.folder_dialog = Some(receiver);
    }

    /// Show the MCP server for AI agents. A change applies and saves at once.
    fn agent_section(&mut self, ui: &mut Ui, (error, state): &(bool, String)) {
        ui.strong("Agents");
        ui.weak(
            "AI agents (for example Claude Code) can use Sounder through the Model Context \
             Protocol (MCP). The server listens only on this computer and needs the token.",
        );
        let mut on = self.saved.agent_server;
        if ui
            .checkbox(&mut on, "Allow MCP connections")
            .hint("Start a server on 127.0.0.1. Agents can change and render the project.")
            .changed()
        {
            let token = if self.saved.agent_token.is_empty() {
                match crate::mcp::server::new_token() {
                    Ok(token) => token,
                    Err(error) => {
                        self.message = Some((true, error));
                        return;
                    }
                }
            } else {
                self.saved.agent_token.clone()
            };
            let result = self.update(|s| {
                s.agent_server = on;
                s.agent_token.clone_from(&token);
            });
            self.report(result);
        }
        let mut port = self.saved.agent_port;
        ui.horizontal(|ui| {
            ui.label("Port");
            if ui
                .add(DragValue::new(&mut port).range(1_024..=65_535))
                .changed()
            {
                let result = self.update(|s| s.agent_port = port);
                self.report(result);
            }
            let text = RichText::new(state);
            ui.label(if *error {
                text.color(super::theme::Palette::of_ui(ui).error)
            } else {
                text
            });
        });
        if self.saved.agent_token.is_empty() {
            return;
        }
        let config = format!(
            "claude mcp add --transport http sounder http://127.0.0.1:{}/mcp --header \"Authorization: Bearer {}\"",
            self.saved.agent_port, self.saved.agent_token
        );
        ui.horizontal(|ui| {
            if ui
                .button("Copy the command for Claude Code")
                .hint(
                    "Copy the command that connects Claude Code to this server. It has the token.",
                )
                .clicked()
            {
                ui.ctx().copy_text(config.clone());
            }
            if ui
                .button("New token")
                .hint("Make a new token. Agents with the old token cannot connect.")
                .clicked()
            {
                let result = crate::mcp::server::new_token()
                    .and_then(|token| self.update(|s| s.agent_token.clone_from(&token)));
                self.report(result);
            }
        });
        if ui
            .button("Test connection")
            .hint("Send a test request with the token to the server, like an agent does")
            .clicked()
        {
            self.message = Some(
                match crate::mcp::server::test_connection(
                    self.saved.agent_port,
                    &self.saved.agent_token,
                ) {
                    Ok(text) => (false, text),
                    Err(text) if !self.saved.agent_server => (
                        true,
                        format!("{text} Turn on \"Allow MCP connections\" first."),
                    ),
                    Err(text) => (true, text),
                },
            );
        }
        ui.weak("Agents can use files in the project folder, the Sounder data folder and these folders:");
        let mut remove = None;
        for (index, folder) in self.saved.agent_paths.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button("✕")
                    .hint("Agents cannot use this folder")
                    .clicked()
                {
                    remove = Some(index);
                }
                ui.monospace(folder.display().to_string());
            });
        }
        if let Some(index) = remove {
            let result = self.update(|s| {
                s.agent_paths.remove(index);
            });
            self.report(result);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.agent_folder_text)
                    .hint_text("Folder path for agents")
                    .desired_width(220.0),
            );
            if ui.button("Allow").clicked() && !self.agent_folder_text.trim().is_empty() {
                let path = PathBuf::from(self.agent_folder_text.trim());
                if path.is_dir() {
                    self.agent_folder_text.clear();
                    let result = self.update(|s| {
                        if !s.agent_paths.contains(&path) {
                            s.agent_paths.push(path.clone());
                        }
                    });
                    self.report(result);
                } else {
                    self.message = Some((true, format!("{} is not a folder.", path.display())));
                }
            }
            if ui
                .button("Allow the browser folders")
                .hint("Agents can also use the browser folders above.")
                .clicked()
            {
                let result = self.update(|s| {
                    for folder in &s.user_folders {
                        if !s.agent_paths.contains(folder) {
                            s.agent_paths.push(folder.clone());
                        }
                    }
                });
                self.report(result);
            }
        });
    }

    /// Add a browser folder if it exists and is not in the list yet.
    fn add_folder(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.message = Some((true, format!("{} is not a folder.", path.display())));
            return;
        }
        let result = self.update(|s| {
            if !s.user_folders.contains(&path) {
                s.user_folders.push(path.clone());
            }
        });
        self.report(result);
    }

    /// Show the error of a settings write in the window.
    fn report(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.message = Some((true, error));
        }
    }

    /// Apply the settings to the program and write the settings file.
    fn apply(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let draft = self.draft.clone();
        let mut errors = Vec::new();
        // The MIDI ports and the clock change only with their own settings:
        // a change of the theme does not stop the clock output.
        let midi_changed = draft.midi_inputs != self.applied.midi_inputs
            || draft.midi_outputs != self.applied.midi_outputs
            || draft.clock_outputs != self.applied.clock_outputs
            || draft.clock_follow != self.applied.clock_follow;
        let surfaces_changed = draft.surfaces != self.applied.surfaces;
        self.applied = draft.clone();

        controller.set_output_request(OutputRequest {
            device_id: draft.output_device.clone(),
            block_size: draft.block_size,
            sample_rate: draft.sample_rate,
        });
        controller.set_input_device(draft.input_device.clone());
        if midi_changed {
            errors.extend(apply_midi(controller, &draft));
        }
        // A surface without both ports waits for the user: no error yet.
        if surfaces_changed {
            let ready: Vec<_> = draft
                .surfaces
                .iter()
                .filter(|s| !s.input.is_empty() && !s.output.is_empty())
                .cloned()
                .collect();
            errors.extend(controller.set_surfaces(&ready));
        }
        controller.set_realtime(draft.realtime);
        if let Err(error) = controller.set_threads(draft.threads) {
            errors.push(error);
        }
        controller.set_stream_threshold(draft.stream_threshold);
        controller.set_warp_new_loops(draft.warp_new_loops);
        controller.set_cue(draft.cue_output.then_some(draft.cue_volume));
        apply_theme(ctx, draft.theme);
        apply_interface(ctx, &draft);

        if let Some(path) = &self.path
            && let Err(error) = draft.save(path)
        {
            errors.push(error);
        }
        self.saved = draft;
        self.message = Some(if errors.is_empty() {
            (false, "Applied and saved.".to_owned())
        } else {
            (true, errors.join(" "))
        });
    }
}

/// Use a theme in the window. The high contrast theme replaces the visuals
/// of egui's dark theme. The visuals of each theme have the warning and error
/// colors of the palette.
pub fn apply_theme(ctx: &egui::Context, theme: Theme) {
    let dark = match theme {
        Theme::HighContrast => theme,
        Theme::Dark | Theme::Light => Theme::Dark,
    };
    ctx.set_visuals_of(egui::Theme::Dark, super::theme::visuals(dark));
    ctx.set_visuals_of(egui::Theme::Light, super::theme::visuals(Theme::Light));
    ctx.set_theme(match theme {
        Theme::Dark | Theme::HighContrast => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });
}

/// Use the interface size and the text size of `settings` in the window.
///
/// egui's own zoom keys are off: Ctrl+=, Ctrl+- and Ctrl+0 zoom the timeline.
pub fn apply_interface(ctx: &egui::Context, settings: &Settings) {
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    ctx.set_zoom_factor(clamp_zoom(settings.zoom));
    let extra = if settings.larger_text {
        LARGER_TEXT
    } else {
        0.0
    };
    let defaults = egui::style::default_text_styles();
    ctx.all_styles_mut(|style| {
        for (text_style, font) in &defaults {
            let font = egui::FontId::new(font.size + extra, font.family.clone());
            style.text_styles.insert(text_style.clone(), font);
        }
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
                    .hint(&device.id);
            }
        });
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
fn apply_midi(controller: &mut Controller, settings: &Settings) -> Vec<String> {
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

/// Show the plugin scan: the progress, "Scan all again", the files that Sounder
/// does not use (copies of the built-in synths) and the files that failed
/// with the reason and "Scan again".
fn plugin_section(ui: &mut Ui, controller: &mut Controller) {
    ui.strong("Plugins");
    let running = controller.plugin_scan_running();
    let catalog = controller.plugin_catalog();
    let (clap, vst3) = catalog
        .plugins()
        .iter()
        .fold((0, 0), |(c, v), p| match p.format {
            PluginFormat::Clap => (c + 1, v),
            PluginFormat::Vst3 => (c, v + 1),
        });
    let failed = catalog.errors().to_vec();
    let duplicates = catalog.duplicates().to_vec();
    ui.horizontal(|ui| {
        ui.label(format!(
            "{clap} CLAP and {vst3} VST3 plugins. The Sounder synths are built in."
        ));
        if ui
            .add_enabled(!running, egui::Button::new("Scan all again"))
            .why("A plugin scan runs. Wait for it to end")
            .on_hover_text("Read all plugin files again, also the files that did not change")
            .clicked()
        {
            controller.start_scan(Rescan::All);
        }
    });
    if running {
        super::browser::scan_line(ui, controller.plugin_scan_progress());
    }
    for path in &duplicates {
        ui.weak(format!(
            "Not used: {} (Sounder has this synth built in)",
            path.display()
        ));
    }
    if failed.is_empty() {
        ui.weak("No plugin file failed.");
        return;
    }
    ui.label(format!("Plugins that failed ({}):", failed.len()));
    egui::ScrollArea::vertical()
        .id_salt("failed plugins")
        .max_height(120.0)
        .show(ui, |ui| {
            for error in failed {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!running, egui::Button::new("Scan again").small())
                        .why("A plugin scan runs. Wait for it to end")
                        .on_hover_text("Read this file again, for example after an update")
                        .clicked()
                    {
                        controller.start_scan(Rescan::File(error.path.clone()));
                    }
                    let name = error.path.file_name().map_or_else(
                        || error.path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    ui.label(RichText::new(name).color(ui.visuals().error_fg_color))
                        .on_hover_text(error.path.display().to_string());
                    ui.add(egui::Label::new(RichText::new(&error.message).weak()).truncate())
                        .on_hover_text(&error.message);
                });
            }
        });
}
