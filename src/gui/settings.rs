//! The Settings window: tabs for the audio, the MIDI ports, the plugin
//! folders, the appearance, the folders, the agents and the general settings.
//!
//! Each change applies at once: it changes the running program and writes the
//! settings file. A number field applies at the end of its drag, the cache
//! folder at the end of its text edit. A change of the output device, the
//! block size, the sample rate or the threads starts the audio output again.

mod agents;
mod appearance;
mod apply;
mod audio;
mod folders;
mod general;
mod midi;
mod plugins;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use eframe::egui::{self, Label, RichText, ScrollArea, Ui, Vec2, vec2};
use sounder_io::audio::{self as audio_io, DeviceInfo};
use sounder_io::midi::MidiPort;

use self::folders::{FolderFor, FolderPicker};
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::settings::Settings;

#[cfg(test)]
pub use self::apply::{LARGER_TEXT, apply_theme};
pub use self::apply::{apply_interface, apply_look};
pub use self::audio::next_block_size;

/// The size of the content of the window at its first opening, in points.
const WINDOW_SIZE: Vec2 = vec2(660.0, 620.0);

/// The smallest size of the content of the window, in points.
const MIN_WINDOW_SIZE: Vec2 = vec2(480.0, 260.0);

/// A tab of the Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// The audio devices, the threads and the cue output.
    #[default]
    Audio,
    /// The MIDI ports, the MIDI clock and the control surfaces.
    Midi,
    /// The plugin folders and the plugin scan.
    Plugins,
    /// The theme, the colors and the sizes.
    Appearance,
    /// The browser folders and the cache folder.
    Folders,
    /// The MCP server for AI agents.
    Agents,
    /// The start project, the transport and the editors.
    General,
}

impl Tab {
    /// All tabs in their order.
    pub const ALL: [Tab; 7] = [
        Tab::Audio,
        Tab::Midi,
        Tab::Plugins,
        Tab::Appearance,
        Tab::Folders,
        Tab::Agents,
        Tab::General,
    ];

    /// The name of the tab.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Audio => "Audio",
            Tab::Midi => "MIDI",
            Tab::Plugins => "Plugins",
            Tab::Appearance => "Appearance",
            Tab::Folders => "Folders",
            Tab::Agents => "Agents",
            Tab::General => "General",
        }
    }
}

/// The state of the Settings window.
pub struct SettingsUi {
    /// Tells if the window is open.
    pub open: bool,
    /// The tab that shows.
    pub tab: Tab,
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
    /// The change of the ports that the lists show (see [`Controller::midi_ports_revision`]).
    midi_revision: u64,
    /// The text for the cache folder field.
    cache_text: String,
    /// The last message of the window: an error or a confirmation.
    message: Option<(bool, String)>,
    /// The text for a new browser folder.
    folder_text: String,
    /// The text for a new VST3 folder.
    vst3_text: String,
    /// The text for a new CLAP folder.
    clap_text: String,
    /// The folder dialog of the system. Tests put their answer here.
    pub(super) folder_picker: FolderPicker,
    /// The result of an open folder dialog.
    folder_dialog: Option<(FolderFor, Receiver<Option<PathBuf>>)>,
    /// The text for a new folder that agents can use.
    agent_folder_text: String,
    /// Tells if the warning of the strobe shows.
    strobe_question: bool,
}

impl SettingsUi {
    /// Make the window state for the settings of the file at `path`.
    pub fn new(saved: Settings, path: Option<PathBuf>) -> Self {
        Self {
            open: false,
            tab: Tab::default(),
            draft: saved.clone(),
            applied: saved.clone(),
            saved,
            path,
            outputs: Vec::new(),
            inputs: Vec::new(),
            midi_inputs: Vec::new(),
            midi_outputs: Vec::new(),
            midi_revision: 0,
            cache_text: String::new(),
            message: None,
            folder_text: String::new(),
            vst3_text: String::new(),
            clap_text: String::new(),
            folder_picker: Arc::new(|title| rfd::FileDialog::new().set_title(title).pick_folder()),
            folder_dialog: None,
            agent_folder_text: String::new(),
            strobe_question: false,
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
        self.strobe_question = false;
        if !self.open {
            return;
        }
        self.outputs = audio_io::output_devices().unwrap_or_default();
        self.inputs = audio_io::input_devices().unwrap_or_default();
        self.read_midi_ports(controller);
        self.draft = self.saved.clone();
        // The MIDI window can change the outputs: show the ports that are open now. The input
        // ports come from the controller in each frame.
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
        self.take_folder(controller);
        if self.open && self.midi_revision != controller.midi_ports_revision() {
            self.read_midi_ports(controller);
        }
        let mut open = self.open;
        let screen = ctx.content_rect().size() - vec2(40.0, 80.0);
        egui::Window::new("Settings")
            .open(&mut open)
            .default_size(WINDOW_SIZE.min(screen))
            .min_size(MIN_WINDOW_SIZE.min(screen))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for tab in Tab::ALL {
                        ui.selectable_value(&mut self.tab, tab, tab.label());
                    }
                });
                ui.separator();
                // The tab scrolls in the rest of the window, so the window
                // keeps its size when the tab changes.
                let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
                let height = (ui.available_height() - 3.0 * line).max(60.0);
                ScrollArea::vertical()
                    .id_salt(("settings", self.tab.label()))
                    .auto_shrink(false)
                    .max_height(height)
                    .show(ui, |ui| self.tab_content(ui, controller, agent_state));
                ui.separator();
                self.footer(ui);
            });
        // Each change applies at once, after a drag of a number field ends.
        if self.draft != self.applied && !ctx.egui_is_using_pointer() {
            self.apply(ctx, controller);
        }
        self.open = open;
    }

    /// Show the settings of the open tab.
    fn tab_content(
        &mut self,
        ui: &mut Ui,
        controller: &mut Controller,
        agent_state: &(bool, String),
    ) {
        match self.tab {
            Tab::Audio => {
                self.audio_section(ui);
                ui.separator();
                self.processing_section(ui);
            }
            Tab::Midi => {
                self.midi_section(ui, controller);
                ui.separator();
                self.controller_section(ui, controller);
            }
            Tab::Plugins => self.plugins_tab(ui, controller),
            Tab::Appearance => self.appearance_tab(ui),
            Tab::Folders => {
                self.folder_section(ui);
                ui.separator();
                self.cache_section(ui);
            }
            Tab::Agents => self.agent_section(ui, agent_state),
            Tab::General => self.general_section(ui),
        }
    }

    /// Show "Defaults", the last message and the place of the settings file:
    /// two rows that keep their height.
    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui
                .button("Defaults")
                .hint(format!(
                    "Use the default settings of the tab {}. They apply at once.",
                    self.tab.label()
                ))
                .clicked()
            {
                self.reset_tab();
            }
            if let Some((error, text)) = &self.message {
                let shown = RichText::new(text);
                let shown = if *error {
                    shown.color(super::theme::Palette::of_ui(ui).error)
                } else {
                    shown
                };
                ui.add(Label::new(shown).truncate()).on_hover_text(text);
            }
        });
        let text = match &self.path {
            Some(path) => format!("Settings file: {}", path.display()),
            None => "No configuration folder: the settings are not saved.".to_owned(),
        };
        ui.add(Label::new(RichText::new(&text).weak()).truncate())
            .on_hover_text(&text);
    }

    /// Put the default values of the open tab into the draft. The other tabs
    /// keep their settings.
    fn reset_tab(&mut self) {
        let new = Settings::default();
        match self.tab {
            Tab::Audio => self.reset_audio(new),
            Tab::Midi => self.reset_midi(new),
            Tab::Plugins => self.reset_plugins(new),
            Tab::Appearance => self.reset_appearance(new),
            Tab::Folders => self.reset_folders(new),
            Tab::Agents => self.reset_agents(new),
            Tab::General => self.reset_general(new),
        }
    }

    /// Show the error of a settings write in the window.
    fn report(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.message = Some((true, error));
        }
    }
}
