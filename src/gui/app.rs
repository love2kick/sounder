//! The application of the window: its state ([`SounderApp`]) and the steps of a frame.
//!
//! The parts of the application are in `app/`: each one has the functions of [`SounderApp`]
//! for one subject.

mod changes;
mod choosers;
mod dialog_files;
mod dialogs;
mod edit_keys;
mod edits;
mod file_drop;
mod file_flow;
mod frame;
mod frame_times;
mod input;
mod key_queue;
mod main_menus;
mod meters;
mod overlays;
mod panels;
mod playing;
mod rename_window;
mod saved;
mod selection;
mod shortcut_keys;
mod song_window;
mod startup;
mod status_bar;
mod steps;
mod tabs_view;
#[cfg(test)]
mod tests;
mod toasts;
mod track_selection;
mod whats_new;
mod window_actions;
mod windows;

use std::path::PathBuf;

use eframe::egui::{self, Ui};

use dialogs::FileDialog;
use edit_keys::clipboard_events_to_keys;
use file_drop::drop_overlay;
use frame::FrameState;
use frame_times::FrameTimes;
use key_queue::KeyQueue;
use meters::Meters;
use panels::InfoView;
use rename_window::RenameWindow;
use song_window::MakeSong;
use startup::{StartChoices, open_settings_from_env, window_from_env};
use tabs_view::recent_buttons;
use toasts::{StatusNote, Toasts};
use track_selection::TrackSelection;
use whats_new::WhatsNew;
use windows::FloatingWindows;

use crate::candidates::Candidates;
use crate::controller::Controller;
use crate::gui::arrangement::ArrangementUi;
use crate::gui::clip_editor::ClipEditorUi;
use crate::gui::file::FileUi;
use crate::gui::keyboard::ComputerKeyboard;
use crate::gui::midi::MidiPorts;
use crate::gui::mixer::MixerUi;
use crate::gui::project_view::ShownProject;
use crate::gui::session::SessionUi;
use crate::gui::settings::SettingsUi;
use crate::gui::{
    again, agents, automation_chooser, browser, detail, devices, engine_load, help, messages,
    monitor, notes, palette, plugin_params, screenshot, shortcut_sheet, sound_chooser, tabs,
    updates, wake_watch, wave_editor, window_state,
};
#[cfg(test)]
pub(super) use dialogs::DialogTarget;
pub(super) use edit_keys::{hold_tab_keys, key_events};
pub(super) use selection::first_clip;
pub(super) use startup::window_size_from_env;
pub(super) use status_bar::status_spinner;
pub(super) use tabs_view::View;
pub(super) use toasts::{Toast, ToastUndo};
#[cfg(test)]
pub(super) use whats_new::{WHATS_NEW, WHATS_NEW_SHORT, whats_new_title};
#[cfg(test)]
pub(super) use windows::window_id;

/// The largest height of the device panel as a part of the window height.
pub(super) const MAX_PANEL_PART: f32 = 0.8;

/// The state of the window.
pub(super) struct SounderApp {
    /// The controller. `None` after the window closed.
    pub(super) controller: Option<Controller>,
    /// The key presses for the next frame.
    pub(super) keys: KeyQueue,
    /// The floating windows that Escape closes.
    pub(super) windows: FloatingWindows,
    /// The meters and the moving lines.
    meters: Meters,
    /// The warning about the engine load and its popup.
    pub(super) engine_load: engine_load::EngineLoadUi,
    /// The times of the last frames.
    pub(super) frame_times: FrameTimes,
    /// All messages for the user, grouped, the newest last.
    log: messages::Log,
    /// The last console line of the palette with a printed answer, and the answer.
    console_answer: Option<(String, String)>,
    /// The open file dialog.
    dialog: FileDialog,
    /// The last main view. It shows when no clip, device or agent tab is active.
    pub(super) view: View,
    /// The tabs of the view tab bar.
    pub(super) tabs: tabs::Tabs,
    /// The project that the window shows, and the saved views.
    pub(super) shown_project: ShownProject,
    /// Tells if the input of this frame comes from the window tools of an
    /// agent: a tab that opens gets the agent mark.
    agent_input: bool,
    pub(super) session: SessionUi,
    pub(super) arrangement: ArrangementUi,
    pub(super) editor: ClipEditorUi,
    pub(super) keyboard: ComputerKeyboard,
    midi_ports: MidiPorts,
    /// The device panel: its channel and the selected device.
    pub(super) devices: devices::DevicePanelUi,
    /// The part of the detail area with the clip editor in the last frame, or
    /// `None` if the editor did not show.
    pub(super) editor_rect: Option<egui::Rect>,
    /// The area of the view (Session, Arrangement, Mixer) and of the detail
    /// area in the last frame, for the window tests.
    #[cfg(test)]
    pub(super) layout_rects: (egui::Rect, egui::Rect),
    /// What the window does at the start for the live checks.
    startup: StartChoices,
    /// The selected track or channel.
    pub(super) selection: TrackSelection,
    /// The mouse work on the detail area and its state in the last frame.
    pub(super) detail: detail::DetailUi,
    /// The state of the mixer.
    pub(super) mixer: MixerUi,
    /// The window that asks for a name.
    rename: RenameWindow,
    /// The question of "Make song" with the chosen place, if it is open.
    pub(super) make_song: Option<MakeSong>,
    pub(super) file: FileUi,
    /// The project file that the system asked to open (see [`open_event`]).
    pub(super) system_file: Option<PathBuf>,
    pub(super) settings: SettingsUi,
    pub(super) help: help::HelpUi,
    /// The cheat sheet of the keys.
    pub(super) sheet: shortcut_sheet::ShortcutSheet,
    pub(super) palette: palette::PaletteUi,
    /// The window "Add automation".
    pub(super) automation: automation_chooser::AutomationChooser,
    /// The window "Add instrument".
    pub(super) sounds: sound_chooser::SoundChooser,
    /// The window "What's new".
    pub(super) whats_new: WhatsNew,
    /// The check for a new version. [`super::run`] turns it on.
    pub(super) updates: updates::UpdatesUi,
    /// The notes: the button, the field and the window.
    pub(super) notes: notes::NotesUi,
    /// "Dim", "Mono", "Ref" and the window "Reference".
    pub(super) monitor: monitor::MonitorUi,
    /// The short messages in the view.
    pub(super) toasts: Toasts,
    /// The text at the end of the status bar for some seconds.
    pub(super) status_note: Option<StatusNote>,
    /// The last command, for F4.
    pub(super) again: again::Again,
    /// What the info view shows.
    pub(super) info: InfoView,
    /// The browser panel.
    pub(super) browser: browser::BrowserUi,
    /// The screenshot that `SOUNDER_SCREENSHOT` asks for, or `None`.
    screenshot: Option<screenshot::Screenshot>,
    /// The MCP server for AI agents and its log.
    pub(super) agents: agents::AgentsUi,
    /// The window with all parameters of a plugin.
    pub(super) plugin_params: plugin_params::PluginParamsUi,
    /// The wavetable editor window of Synth v2.
    pub(super) wave_editor: wave_editor::WaveEditorUi,
    /// The thread that wakes the window for the news of the engine, or
    /// `None` before the first frame.
    wake_watch: Option<wake_watch::WakeWatch>,
    /// The state of the main window for the settings.
    window_watch: window_state::WindowWatch,
    /// The state of the browser window for the settings, or `None` while it is closed.
    browser_watch: Option<window_state::WindowWatch>,
}

impl SounderApp {
    /// Make the window for the project of `controller`.
    pub(super) fn new(mut controller: Controller, mut settings: SettingsUi) -> Self {
        *controller.candidates_mut() = Candidates::new(settings.saved().candidates.clone());
        let ports = settings.saved();
        controller.use_midi_choices(&ports.midi_inputs, &ports.midi_choices);
        controller.set_monitor_choices(settings.saved().monitor_choices());
        let mut agents = agents::AgentsUi::new(settings.saved());
        agents.show_panel = window_from_env("agent");
        open_settings_from_env(&mut settings);
        let saved = settings.saved();
        let same_project = saved.view_tabs_project.as_deref() == controller.project_path();
        let tabs = tabs::Tabs::new(&saved.view_tabs, same_project);
        let window_watch =
            window_state::WindowWatch::new(window_size_from_env().is_none(), saved.window, true);
        let mixer = MixerUi::new(saved);
        let browser = browser::BrowserUi::new(saved);
        let mut session = SessionUi::default();
        session.recent_projects = recent_buttons();
        session.mixer_row = saved.session_mixer_row;
        let mut app = Self {
            whats_new: WhatsNew::at_start(saved),
            updates: updates::UpdatesUi::new(None),
            shown_project: ShownProject::new(&controller),
            controller: Some(controller),
            meters: Meters::new(),
            engine_load: engine_load::EngineLoadUi::default(),
            frame_times: FrameTimes::new(),
            log: messages::Log::default(),
            console_answer: None,
            dialog: FileDialog::default(),
            view: View::from_env(),
            tabs,
            agent_input: false,
            session,
            arrangement: ArrangementUi::default(),
            editor: ClipEditorUi::default(),
            keyboard: ComputerKeyboard::default(),
            midi_ports: MidiPorts::default(),
            devices: devices::DevicePanelUi::default(),
            editor_rect: None,
            #[cfg(test)]
            layout_rects: (egui::Rect::NOTHING, egui::Rect::NOTHING),
            keys: KeyQueue::default(),
            windows: FloatingWindows::from_env(),
            startup: StartChoices::from_env(),
            selection: TrackSelection::default(),
            detail: detail::DetailUi::default(),
            mixer,
            rename: RenameWindow::default(),
            make_song: None,
            file: FileUi::default(),
            system_file: None,
            settings,
            help: help::HelpUi::with_open(window_from_env("help")),
            sheet: shortcut_sheet::ShortcutSheet::with_open(window_from_env("shortcuts")),
            palette: palette::PaletteUi::from_env(window_from_env("palette")),
            automation: automation_chooser::AutomationChooser::default(),
            sounds: sound_chooser::SoundChooser::default(),
            notes: notes::NotesUi::with_open(window_from_env("notes")),
            monitor: monitor::MonitorUi::with_open(window_from_env("reference")),
            toasts: Toasts::default(),
            status_note: None,
            again: again::Again::default(),
            info: InfoView::default(),
            browser,
            screenshot: screenshot::Screenshot::from_env(),
            agents,
            plugin_params: plugin_params::PluginParamsUi::default(),
            wave_editor: wave_editor::WaveEditorUi::default(),
            wake_watch: None,
            window_watch,
            browser_watch: None,
        };
        if let Some(mut controller) = app.controller.take() {
            app.restore_project_view(&mut controller);
            app.controller = Some(controller);
        }
        app
    }

    /// Save the picture that `SOUNDER_SCREENSHOT` asks for. After it, the window can close.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        if let Some(shot) = &mut self.screenshot
            && shot.update(ctx)
        {
            self.file.allow_close = true;
        }
    }

    /// Put a text on the clipboard of the system after a copy in the window.
    fn fill_system_clipboard(&mut self, frame: &FrameState) {
        if self.keys.take_copy() {
            // The window gets Ctrl+V only while the system clipboard has a text.
            let text = frame
                .controller
                .clipboard_text()
                .unwrap_or_else(|| "copy".into());
            frame.ctx.copy_text(format!("Sounder: {text}"));
        }
    }
}

impl eframe::App for SounderApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if !ctx.egui_wants_keyboard_input() {
            clipboard_events_to_keys(&mut raw_input.events);
        }
        self.keys.move_into(&mut raw_input.events);
        hold_tab_keys(ctx, &mut raw_input.events);
        self.keys.watch_copy(&raw_input.events);
    }

    fn ui(&mut self, ui: &mut Ui, window: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_first_keys(&ctx);
        let Some(controller) = self.controller.take() else {
            return;
        };
        // The order of the steps is a part of the behavior: a step sees what the steps before
        // it changed, and the actions run after the views.
        let mut frame = FrameState::new(ctx, controller);
        self.follow_work(&mut frame);
        self.read_input(&mut frame);
        let areas = self.show_panels(ui, &mut frame);
        self.finish_drags(&mut frame, &areas);
        self.show_overlays(&mut frame, &areas);
        drop_overlay(&frame.ctx);
        self.take_screenshot(&frame.ctx);
        self.fill_system_clipboard(&frame);
        self.run_actions(&mut frame);
        self.end_frame(frame, window);
    }

    fn on_exit(&mut self) {
        self.save_project_view();
        if self.browser.is_unsaved(self.settings.saved()) {
            self.save_browser();
        }
        if let Some(state) = self.window_watch.take_unsaved() {
            self.update_settings(move |s| s.window = Some(state));
        }
        if let Some(state) = self.browser_watch.as_mut().and_then(|w| w.take_unsaved()) {
            self.update_settings(move |s| s.browser_window_state = Some(state));
        }
        if let Some(mut controller) = self.controller.take() {
            // The loop ended without the question about unsaved changes, for example at the end
            // of the session on macOS: the next start offers them.
            if !self.file.allow_close {
                controller.autosave_now();
            }
            controller.shutdown();
        }
        crate::mcp::ears::clear_cache();
        crate::stop_watch::reach(crate::stop_watch::Stage::Stopped);
    }
}
